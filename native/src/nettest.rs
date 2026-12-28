//! Tests against the real services (run by hand: `cargo test -- --ignored --nocapture net_`).
//! They search, get a song's sound in each format the services give, and decode its first
//! seconds into memory: nothing is played on the sound card.

#![cfg(test)]

use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Arc;
use std::time::{Duration, Instant};

use crate::audio::decode::{Block, Decoder, RING_BLOCKS};
use crate::audio::source::Spec;
use crate::services::{soundcloud, youtube};

fn init() {
    std::env::set_var("EVPLAYER_NO_IMPORT", "1");
    // EVP_DATA: a copy of a real data folder, for the tests that look at a library
    let dir = std::env::var_os("EVP_DATA").map(std::path::PathBuf::from).unwrap_or_else(|| std::env::temp_dir().join("evplayer-native-nettest"));
    let _ = std::fs::create_dir_all(&dir);
    crate::state::init(dir);
}

/// decode `spec` until `seconds` of sound are in; the loudest sample and the codec
fn decode_some(spec: Spec, seconds: f64) -> Result<(f32, String, u32), String> {
    let (prod, mut cons) = rtrb::RingBuffer::<Block>::new(RING_BLOCKS);
    let dec = Decoder::start(spec, 0.0, prod);
    let started = Instant::now();
    let mut frames = 0usize;
    let mut peak = 0f32;
    loop {
        if let Some(e) = dec.track.error() {
            return Err(e);
        }
        if started.elapsed() > Duration::from_secs(40) {
            return Err(format!("too slow: {frames} frames in 40 s"));
        }
        match cons.pop() {
            Ok(b) => {
                for s in &b.data[..b.len as usize * 2] {
                    peak = peak.max(s.abs());
                }
                frames += b.len as usize;
                let rate = dec.track.rate.load(Ordering::Relaxed);
                if frames as f64 / rate as f64 >= seconds || b.end {
                    return Ok((peak, dec.track.codec.lock().unwrap().clone(), rate));
                }
            }
            Err(_) => std::thread::sleep(Duration::from_millis(5)),
        }
    }
}

#[test]
#[ignore]
fn net_youtube_plays_aac_and_opus() {
    init();
    let found = youtube::search("daft punk one more time").expect("search");
    assert!(!found.is_empty());
    let id = youtube::video_id_of(&found[0].id).unwrap().to_string();
    let d = youtube::resolve_audio(&id).expect("resolve");
    println!("youtube: itag {} {} via {}", d.itag, d.quality(), &d.user_agent[..20]);
    let started = Instant::now();
    let (peak, codec, rate) = decode_some(Spec::Http { url: d.url.clone(), user_agent: Some(d.user_agent.to_string()) }, 8.0).expect("decode");
    println!("  decoded 8 s of {codec} at {rate} Hz in {:?}, peak {peak:.3}", started.elapsed());
    assert!(peak > 0.01, "silence");
    // Opus in WebM, through libopus
    let o = youtube::resolve_audio_in(&id, &[251, 250, 249]).expect("opus");
    assert_eq!(o.codec, "opus");
    let started = Instant::now();
    let (peak, codec, rate) = decode_some(Spec::Http { url: o.url.clone(), user_agent: Some(o.user_agent.to_string()) }, 8.0).expect("decode opus");
    println!("  decoded 8 s of {codec} (itag {}) at {rate} Hz in {:?}, peak {peak:.3}", o.itag, started.elapsed());
    assert_eq!(rate, 48_000);
    assert!(peak > 0.01, "silence");
}

/// a jump into the middle lands there in both YouTube formats (the seek reads the file's index)
#[test]
#[ignore]
fn net_youtube_seeks_in_both_formats() {
    init();
    let found = youtube::search("radiohead paranoid android").expect("search");
    let id = youtube::video_id_of(&found[0].id).unwrap().to_string();
    for order in [[251u32, 250], [140, 139]] {
        let d = youtube::resolve_audio_in(&id, &order).expect("resolve");
        let (prod, mut cons) = rtrb::RingBuffer::<Block>::new(RING_BLOCKS);
        let dec = Decoder::start(Spec::Http { url: d.url.clone(), user_agent: Some(d.user_agent.to_string()) }, 0.0, prod);
        let started = Instant::now();
        while !dec.track.ready.load(Ordering::Relaxed) {
            assert!(started.elapsed() < Duration::from_secs(30), "no start");
            std::thread::sleep(Duration::from_millis(10));
        }
        let t = Instant::now();
        let epoch = dec.seek(120_000.0);
        let landed = loop {
            assert!(t.elapsed() < Duration::from_secs(30), "no sound after the jump");
            match cons.pop() {
                Ok(b) if b.epoch == epoch && b.len > 0 => break b.pos as f64 / dec.track.rate.load(Ordering::Relaxed) as f64,
                Ok(_) => {}
                Err(_) => std::thread::sleep(Duration::from_millis(5)),
            }
        };
        println!("itag {}: jumped to {landed:.3} s in {:?}", d.itag, t.elapsed());
        assert!((landed - 120.0).abs() < 0.05, "landed at {landed}");
    }
}

/// how loud real songs are to the volume levelling: both channels mixed into one (as the browser
/// build measures) against each channel by itself
#[test]
#[ignore]
fn net_songs_measured_in_mono_and_in_stereo() {
    init();
    let songs: Vec<_> = ["phonk", "русский рэп", "pop hits", "metal", "edm", "indie rock"].iter().filter_map(|q| soundcloud::search(q).ok()?.0.into_iter().find(|t| !t.preview && t.duration_ms > 90_000.0)).collect();
    let jobs: Vec<_> = songs.into_iter().map(|t| std::thread::spawn(move || {
        let s = soundcloud::streams(&t.id).ok()?.iter().find_map(|tr| soundcloud::stream_url(tr).ok())?;
        let spec = if s.hls { Spec::Hls { url: s.url } } else { Spec::Http { url: s.url, user_agent: None } };
        let (prod, mut cons) = rtrb::RingBuffer::<Block>::new(RING_BLOCKS);
        let _dec = Decoder::start(spec, 40_000.0, prod);
        let (started, mut n, mut mono, mut stereo, mut peak) = (Instant::now(), 0usize, 0f64, 0f64, 0f32);
        while n < 44_100 * 30 && started.elapsed() < Duration::from_secs(40) {
            let Ok(b) = cons.pop() else {
                std::thread::sleep(Duration::from_millis(5));
                continue;
            };
            for f in b.data[..b.len as usize * 2].chunks_exact(2) {
                mono += ((f[0] + f[1]) as f64 / 2.0).powi(2);
                stereo += (f[0] as f64).powi(2) / 2.0 + (f[1] as f64).powi(2) / 2.0;
                peak = peak.max(f[0].abs()).max(f[1].abs());
            }
            n += b.len as usize;
        }
        let db = |p: f64| 10.0 * (p / n as f64).log10();
        Some(format!("{:6.1} dB in mono, {:6.1} in stereo, {:4.1} apart, peak {peak:.2}", db(mono), db(stereo), db(stereo) - db(mono)))
    })).collect();
    let seen: Vec<String> = jobs.into_iter().filter_map(|j| j.join().ok()?).collect();
    println!("{}", seen.join("\n"));
    assert!(!seen.is_empty(), "no song was read");
}

#[test]
#[ignore]
fn net_soundcloud_plays_every_format() {
    init();
    let (tracks, _) = soundcloud::search("lofi hip hop").expect("search");
    let mut tried = 0;
    for t in tracks.iter().filter(|t| !t.preview).take(6) {
        let Ok(list) = soundcloud::streams(&t.id) else { continue };
        for tr in list {
            let Ok(s) = soundcloud::stream_url(&tr) else { continue };
            let spec = if s.hls { Spec::Hls { url: s.url.clone() } } else { Spec::Http { url: s.url.clone(), user_agent: None } };
            let started = Instant::now();
            match decode_some(spec, 6.0) {
                Ok((peak, codec, rate)) => {
                    println!("soundcloud {} {} ({}): {codec} {rate} Hz, peak {peak:.3}, {:?}", tr.protocol, tr.mime, s.quality, started.elapsed());
                    assert!(peak > 0.001, "silence");
                    tried += 1;
                }
                Err(e) => println!("soundcloud {} {}: FAILED {e}", tr.protocol, tr.mime),
            }
        }
        if tried >= 3 {
            break;
        }
    }
    assert!(tried > 0, "no SoundCloud format decoded");
}

/// decode `spec` to its very end; the seconds of sound that came out and why it stopped
fn decode_all(spec: Spec) -> (f64, String) {
    let (prod, mut cons) = rtrb::RingBuffer::<Block>::new(RING_BLOCKS);
    let dec = Decoder::start(spec, 0.0, prod);
    let started = Instant::now();
    let mut frames = 0usize;
    loop {
        if let Some(e) = dec.track.error() {
            let rate = dec.track.rate.load(Ordering::Relaxed).max(1);
            return (frames as f64 / rate as f64, format!("error: {e}"));
        }
        if started.elapsed() > Duration::from_secs(240) {
            let rate = dec.track.rate.load(Ordering::Relaxed).max(1);
            return (frames as f64 / rate as f64, "too slow".into());
        }
        match cons.pop() {
            Ok(b) => {
                frames += b.len as usize;
                if b.end {
                    let rate = dec.track.rate.load(Ordering::Relaxed).max(1);
                    return (frames as f64 / rate as f64, "end".into());
                }
            }
            Err(_) => std::thread::sleep(Duration::from_millis(2)),
        }
    }
}

/// the length the player is told for a SoundCloud stream is the whole song's (an HLS stream's
/// first piece once passed for the song: the player faded into the next one after seconds)
#[test]
#[ignore]
fn net_the_length_is_the_whole_song() {
    init();
    std::env::set_var("EVPLAYER_TRACE", "1");
    let (tracks, _) = soundcloud::search("big baby tape big tymers").expect("search");
    let t = tracks.iter().find(|t| !t.preview).expect("a song");
    let mut checked = 0;
    for tr in soundcloud::streams(&t.id).expect("streams") {
        let Ok(s) = soundcloud::stream_url(&tr) else { continue };
        let spec = if s.hls { Spec::Hls { url: s.url.clone() } } else { Spec::Http { url: s.url.clone(), user_agent: None } };
        let (prod, _cons) = rtrb::RingBuffer::<Block>::new(RING_BLOCKS);
        let dec = Decoder::start(spec, 0.0, prod);
        let started = Instant::now();
        while !dec.track.ready.load(Ordering::Relaxed) && started.elapsed() < Duration::from_secs(30) {
            std::thread::sleep(Duration::from_millis(10));
        }
        let got = dec.track.duration_ms().unwrap_or(0.0);
        println!("{} {}: told {:.1} s, the song is {:.1} s", tr.protocol, tr.mime, got / 1000.0, t.duration_ms / 1000.0);
        assert!((got - t.duration_ms).abs() < 3000.0, "told {got} for a {} ms song", t.duration_ms);
        checked += 1;
    }
    assert!(checked > 0);
}

/// What plays for a song whose own upload does not: the copy chosen, next to the candidates
/// (`cargo test --release net_which_copy -- --ignored --nocapture`, the query in EVP_Q)
#[test]
#[ignore]
fn net_which_copy_plays() {
    init();
    let q = std::env::var("EVP_Q").unwrap_or_else(|_| "пошлая молли школа не нужна".into());
    let (tracks, _) = soundcloud::search(&q).expect("search");
    let st = crate::state::get();
    let r = crate::player::resolve::Resolver::new(crate::library::Library::new(st.data_dir.clone()), crate::offline::Offline::new(&st.data_dir));
    use crate::player::resolve::Resolve;
    for t in tracks.iter().take(4) {
        println!("\nSC «{}» — {} ({:.0} s, preview {}, {})", t.title, t.artist_line(), t.duration_ms / 1000.0, t.preview, t.id);
        let cands: Vec<_> = r.clone().candidates(t, Arc::new(AtomicBool::new(false))).take(3).collect();
        for c in cands {
            match c {
                Ok(c) => println!("   plays: {:?} via {:?}", c.quality, c.via.map(|v| format!("{} — {} ({:.0} s) {}", v.artist_line(), v.title, v.duration_ms / 1000.0, v.id))),
                Err(e) => println!("   failed: {e}"),
            }
        }
    }
    use crate::player::matching::{is_same_recording, search_query_for, simplify, split_title};
    for t in tracks.iter().take(4) {
        for q in [search_query_for(t), simplify(&split_title(t).0)] {
            println!("\nfor «{}» ({:.0} s), YouTube «{q}»:", t.title, t.duration_ms / 1000.0);
            for y in youtube::search(&q).unwrap_or_default().iter().take(8) {
                println!("   {} {} — {} ({:.0} s)", if is_same_recording(t, y, true) { "TAKEN " } else { "      " }, y.artist_line(), y.title, y.duration_ms / 1000.0);
            }
        }
    }
}

/// Whole songs decode to their end in every format (into memory, nothing is played): a song
/// that stopped after its first piece showed only as "plays 10 seconds and skips".
#[test]
#[ignore]
fn net_whole_songs_play_to_the_end() {
    init();
    let mut bad = Vec::new();
    for q in ["big baby tape big tymers", "kizaru bandana", "lofi hip hop"] {
        let (tracks, _) = soundcloud::search(q).expect("search");
        for t in tracks.iter().filter(|t| !t.preview).take(2) {
            let Ok(list) = soundcloud::streams(&t.id) else { continue };
            for tr in list {
                let Ok(s) = soundcloud::stream_url(&tr) else { continue };
                let spec = if s.hls { Spec::Hls { url: s.url.clone() } } else { Spec::Http { url: s.url.clone(), user_agent: None } };
                let (got, why) = decode_all(spec);
                let want = t.duration_ms / 1000.0;
                println!("soundcloud «{}» {} {}: {got:.1} of {want:.1} s ({why})", t.title, tr.protocol, tr.mime);
                if got < want - 3.0 {
                    bad.push(format!("SC {} {} «{}»: {got:.1}/{want:.1} {why}", tr.protocol, tr.mime, t.title));
                }
            }
        }
    }
    for q in ["big baby tape big tymers", "kizaru"] {
        let found = youtube::search(q).expect("search");
        for t in found.iter().take(2) {
            let id = youtube::video_id_of(&t.id).unwrap().to_string();
            for order in [[251u32, 250], [140, 139]] {
                let Ok(d) = youtube::resolve_audio_in(&id, &order) else { continue };
                let (got, why) = decode_all(Spec::Http { url: d.url.clone(), user_agent: Some(d.user_agent.to_string()) });
                let want = t.duration_ms / 1000.0;
                println!("youtube «{}» itag {}: {got:.1} of {want:.1} s ({why})", t.title, d.itag);
                if got < want - 3.0 {
                    bad.push(format!("YT itag {} «{}»: {got:.1}/{want:.1} {why}", d.itag, t.title));
                }
            }
        }
    }
    assert!(bad.is_empty(), "cut short:\n{}", bad.join("\n"));
}

/// The whole player through the real sound card at volume zero (silence is what reaches the
/// speakers): a YouTube song starts, its position moves with the sound card's clock, a seek
/// lands, "next" goes to the next song, a pause stops the clock.
#[test]
#[ignore]
fn net_player_plays_silently_through_the_sound_card() {
    use crate::player::{Player, Status};
    init();
    let st = crate::state::get();
    let library = crate::library::Library::new(st.data_dir.clone());
    let offline = crate::offline::Offline::new(&st.data_dir);
    let resolver = crate::player::resolve::Resolver::new(library, offline);
    let player = Player::new(resolver, || {});
    // silence first, before anything is loaded
    player.set_volume(0.0);
    let a = youtube::search("daft punk around the world").expect("search");
    let b = youtube::search("daft punk harder better faster").expect("search");
    let c = youtube::search("daft punk digital love").expect("search");
    let queue = vec![a[0].clone(), b[0].clone(), c[0].clone()];
    let wait = |what: &str, f: &dyn Fn() -> bool| {
        let t = Instant::now();
        while !f() {
            assert!(t.elapsed() < Duration::from_secs(40), "waited too long for {what}");
            std::thread::sleep(Duration::from_millis(50));
        }
    };
    player.play_queue(queue.clone(), 0, None);
    wait("playing", &|| player.status() == Status::Playing);
    println!("device: {}", player.device());
    let p0 = player.position_ms();
    std::thread::sleep(Duration::from_millis(1500));
    let p1 = player.position_ms();
    println!("position moved {:.0} ms in 1500 ms", p1 - p0);
    assert!((p1 - p0 - 1500.0).abs() < 250.0, "the clock: {p0} → {p1}");
    player.seek(60_000.0);
    std::thread::sleep(Duration::from_millis(800));
    let p2 = player.position_ms();
    println!("after the seek: {p2:.0}");
    assert!((60_000.0..62_500.0).contains(&p2), "seek: {p2}");
    player.toggle();
    std::thread::sleep(Duration::from_millis(300));
    let paused_at = player.position_ms();
    std::thread::sleep(Duration::from_millis(600));
    assert_eq!(player.status(), Status::Paused);
    assert!((player.position_ms() - paused_at).abs() < 30.0, "a pause stops the clock");
    player.toggle();
    player.next();
    wait("the next song", &|| player.current().map(|t| t.id == queue[1].id).unwrap_or(false) && player.status() == Status::Playing);
    println!("next: {} at {:.0} ms", player.current().unwrap().title, player.position_ms());
    // near the end: the third song is prepared on the other deck and takes over by itself
    let dur = player.view().duration_ms;
    player.seek(dur - 6000.0);
    wait("the song after, gapless", &|| player.current().map(|t| t.id == queue[2].id).unwrap_or(false) && player.status() == Status::Playing);
    println!("took over: {} at {:.0} ms", player.current().unwrap().title, player.position_ms());
    assert!(player.position_ms() < 3000.0);
    assert!(player.view().volume == 0.0);
    player.shutdown();
}

/// the music of «Итоги года» at volume 0: a song starts, the next one takes over, and it all
/// ends when the stories close
#[test]
#[ignore]
fn net_the_recap_plays_its_songs() {
    init();
    let songs: Vec<_> = soundcloud::search("lofi hip hop").expect("search").0.into_iter().filter(|t| !t.preview && t.duration_ms > 90_000.0).take(3).collect();
    let data = std::env::temp_dir().join("evplayer-native-nettest");
    let resolver = crate::player::resolve::Resolver::new(crate::library::Library::new(data.clone()), crate::offline::Offline::new(&data));
    let mut m = crate::player::backing::Backing::start(resolver, 0.0, false);
    let wait = |m: &crate::player::backing::Backing, id: &str| {
        let since = Instant::now();
        while m.now.lock().unwrap().as_deref() != Some(id) {
            assert!(since.elapsed() < Duration::from_secs(25), "the song did not start");
            std::thread::sleep(Duration::from_millis(50));
        }
        println!("started in {:?}", since.elapsed());
    };
    m.play(&songs[0], Some(&songs[1]));
    wait(&m, &songs[0].id);
    m.play(&songs[1], Some(&songs[2]));
    wait(&m, &songs[1].id);
    // through quickly: only the last one asked for matters, and back again works
    m.play(&songs[2], None);
    m.play(&songs[0], None);
    wait(&m, &songs[0].id);
}

#[test]
#[ignore]
fn net_a_song_is_saved_for_offline_and_then_played_from_disk() {
    init();
    let st = crate::state::get();
    let library = crate::library::Library::new(st.data_dir.clone());
    let offline = crate::offline::Offline::new(&st.data_dir);
    let resolver = crate::player::resolve::Resolver::new(library, offline.clone());
    let d = crate::downloads::Downloads::new(offline.clone(), resolver.clone());
    let t = youtube::search("daft punk one more time").expect("search")[0].clone();
    d.remove(std::slice::from_ref(&t.id));
    assert_eq!(d.add(std::slice::from_ref(&t)), 1);
    let started = Instant::now();
    while !d.is_saved(&t.id) {
        let s = d.status();
        assert!(s.failed.is_empty(), "{:?}", s.failed);
        assert!(started.elapsed() < Duration::from_secs(90), "too slow");
        std::thread::sleep(Duration::from_millis(200));
    }
    let entry = d.saved().into_iter().find(|e| e.id == t.id).unwrap();
    println!("saved {} ({} KB, .{}) in {:?}", t.title, entry.size / 1024, entry.ext, started.elapsed());
    use crate::player::resolve::Resolve;
    let first = resolver.candidates(&t, Arc::new(AtomicBool::new(false))).next().unwrap().unwrap();
    assert!(matches!(first.spec, Spec::File(_)), "the saved copy comes first");
    let (peak, codec, _) = decode_some(first.spec, 3.0).expect("decode the saved file");
    println!("  plays from disk: {codec}, peak {peak:.2}");
}

#[test]
#[ignore]
fn net_imports_read_deezer_and_spotify_and_find_the_songs() {
    init();
    for link in ["https://www.deezer.com/album/302127", "https://open.spotify.com/album/2noRn2Aes5aoNVsU6iWThc"] {
        match crate::import::fetch(link) {
            Ok(f) => {
                println!("{link}: «{}», {} names, first {:?}", f.title, f.named.len(), f.named.first().map(|n| (&n.title, &n.artists)));
                if let Some(first) = f.named.first() {
                    let found = crate::import::match_one(first);
                    println!("  found: {:?}", found.map(|t| format!("{} — {} ({})", t.artist_line(), t.title, t.id)));
                }
            }
            Err(e) => println!("{link}: FAILED {e}"),
        }
    }
}

/// a Spotify playlist longer than the embed page's 100 songs, read whole without signing in
#[test]
#[ignore]
fn net_spotify_reads_a_whole_playlist_without_signing_in() {
    init();
    for id in ["37i9dQZF1DX4UtSsGT1Sbe", "37i9dQZF1DXbTxeAdrVG2l", "37i9dQZF1DWXRqgorJj26U"] {
        match crate::services::spotify::guest_playlist(id, None, &|_, _| {}) {
            Ok((named, total)) => {
                println!("{id}: {} songs of {:?}, first {:?}", named.len(), total, named.first().map(|n| (&n.title, &n.artists)));
                assert!(!named.is_empty());
            }
            Err(e) => println!("{id}: FAILED {e}"),
        }
    }
    let f = crate::import::fetch("https://open.spotify.com/playlist/37i9dQZF1DX4UtSsGT1Sbe").expect("import");
    println!("import: «{}» {} names, truncated {}", f.title, f.named.len(), f.truncated);
}

/// two copies in one session on the real relays: what one says the other reads, signed by the
/// first one's key; a sealed note opens only for its addressee
#[test]
#[ignore]
fn net_jam_two_copies_hear_each_other_through_the_relays() {
    use std::sync::mpsc::channel;
    let (tx, rx) = channel::<(serde_json::Value, String)>();
    let tx = std::sync::Mutex::new(tx);
    let started = Instant::now();
    let b = crate::jam::link::Link::open(Box::new(move |m, from| {
        let _ = tx.lock().unwrap().send((m, from));
    }))
    .expect("relays");
    let a = crate::jam::link::Link::open(Box::new(|_, _| {})).expect("relays");
    println!("connected in {:?}", started.elapsed());
    let code = crate::jam::protocol::new_code();
    a.join(&code);
    b.join(&code);
    std::thread::sleep(Duration::from_secs(2));
    let sent = Instant::now();
    a.send(&serde_json::json!({ "t": "chat", "id": "x1", "text": "привет из нативной версии" }));
    let (msg, from) = rx.recv_timeout(Duration::from_secs(10)).expect("the message came through");
    println!("came in {:?}: {msg} from {}", sent.elapsed(), &from[..8]);
    assert_eq!(msg["text"], "привет из нативной версии");
    assert_eq!(from, a.id());
    let sealed = a.seal("JAM-AAAA-BBBB", &b.id()).unwrap();
    assert_eq!(b.unseal(&sealed, &a.id()).as_deref(), Some("JAM-AAAA-BBBB"));
}

/// A whole session on the real relays with two players at volume zero (silence reaches the
/// sound card): the host plays a song, a guest joins by code, and the guest's player plays
/// the same song at the same place; the guest's "next" goes to the host, and both move on.
#[test]
#[ignore]
fn net_jam_a_guest_follows_the_host() {
    use crate::player::{Player, Status};
    init();
    let st = crate::state::get();
    let make = || {
        let library = crate::library::Library::new(st.data_dir.clone());
        let offline = crate::offline::Offline::new(&st.data_dir);
        let p = Player::new(crate::player::resolve::Resolver::new(library, offline), || {});
        p.set_volume(0.0);
        p
    };
    let (hp, gp) = (make(), make());
    let host = crate::jam::engine::Jam::new(hp.clone());
    let guest = crate::jam::engine::Jam::new(gp.clone());
    host.set_profile(Some("Хост".into()), None);
    guest.set_profile(Some("Гость".into()), None);
    let a = youtube::search("daft punk around the world").expect("search");
    let b = youtube::search("daft punk harder better faster").expect("search");
    hp.play_queue(vec![a[0].clone(), b[0].clone()], 0, None);
    let wait = |what: &str, secs: u64, f: &dyn Fn() -> bool| {
        let t = Instant::now();
        while !f() {
            assert!(t.elapsed() < Duration::from_secs(secs), "waited too long for {what}");
            std::thread::sleep(Duration::from_millis(100));
        }
        println!("{what}: {:?}", t.elapsed());
    };
    wait("the host plays", 40, &|| hp.status() == Status::Playing);
    host.start();
    wait("the session is on", 15, &|| host.view().status == crate::jam::engine::JamStatus::Live);
    let code = host.view().code;
    println!("code {code}");
    guest.join(&code);
    wait("the guest is in", 20, &|| guest.view().status == crate::jam::engine::JamStatus::Live && host.view().people.len() == 2);
    wait("the guest plays the host's song", 40, &|| gp.status() == Status::Playing && gp.current().map(|t| t.id.clone()) == hp.current().map(|t| t.id.clone()));
    std::thread::sleep(Duration::from_secs(5));
    let (h, g) = (hp.position_ms(), gp.position_ms());
    println!("host at {h:.0} ms, guest at {g:.0} ms, apart {:.0} ms", (h - g).abs());
    assert!((h - g).abs() < 1600.0, "the guest drifted: {h} vs {g}");
    // the guest's "next" is a request to the host
    gp.next();
    wait("both on the next song", 40, &|| hp.current().map(|t| t.id.clone()) == Some(b[0].id.clone()) && gp.current().map(|t| t.id.clone()) == Some(b[0].id.clone()) && gp.status() == Status::Playing);
    guest.leave();
    wait("the host sees the guest leave", 15, &|| host.view().people.len() == 1);
    host.leave();
    hp.shutdown();
    gp.shutdown();
}

/// what the updater makes of the real latest.json (nothing is installed)
#[test]
#[ignore]
fn net_the_updater_reads_the_latest_release() {
    init();
    crate::updates::check();
    println!("updates: {:?}", crate::updates::status());
    assert!(!matches!(crate::updates::status(), crate::updates::Status::Idle | crate::updates::Status::Checking));
}

/// the author's real signature of the Tauri installer passes the check (into memory only),
/// and the same bytes changed by one do not
#[test]
#[ignore]
fn net_the_release_signature_checks_out() {
    let latest: serde_json::Value = reqwest::blocking::get("https://github.com/Evire1337/evplayer/releases/latest/download/latest.json").unwrap().json().unwrap();
    let entry = &latest["platforms"]["windows-x86_64"];
    let bytes = reqwest::blocking::get(entry["url"].as_str().unwrap()).unwrap().bytes().unwrap().to_vec();
    println!("{} bytes of {}", bytes.len(), entry["url"]);
    crate::updates::verify(&bytes, entry["signature"].as_str().unwrap()).expect("the real signature");
    let mut bad = bytes.clone();
    bad[100] ^= 1;
    assert!(crate::updates::verify(&bad, entry["signature"].as_str().unwrap()).is_err());
}

#[test]
#[ignore]
fn net_the_resolver_finds_a_copy_and_similar_songs() {
    init();
    let st = crate::state::get();
    let library = crate::library::Library::new(st.data_dir.clone());
    let offline = crate::offline::Offline::new(&st.data_dir);
    let r = crate::player::resolve::Resolver::new(library, offline);
    let found = youtube::search("radiohead creep").expect("search");
    let t = found[0].clone();
    let cancel = Arc::new(AtomicBool::new(false));
    use crate::player::resolve::Resolve;
    let first = r.clone().candidates(&t, cancel).find_map(|c| c.ok()).expect("a source");
    println!("first source: {:?} {:?}", first.quality, first.via.map(|v| v.id));
    let similar = r.similar(&t, &Default::default());
    println!("similar: {}", similar.iter().take(5).map(|t| format!("{} — {}", t.artist_line(), t.title)).collect::<Vec<_>>().join("; "));
    assert!(similar.len() >= 5);
}

/// For each SoundCloud upload a query finds (EVP_Q), the YouTube copy the player would take
/// when the upload does not play, with both lengths: a copy of another length or song shows here
#[test]
#[ignore]
fn net_youtube_copy_for_each_upload() {
    init();
    let q = std::env::var("EVP_Q").unwrap_or_else(|_| "школа не нужна".into());
    let (tracks, _) = soundcloud::search(&q).expect("search");
    use crate::player::matching::{copy_order, is_same_recording, search_query_for, simplify, split_title};
    for t in tracks.iter().take(12) {
        let mut found = None;
        for q in [search_query_for(t), simplify(&split_title(t).0)] {
            let mut ranked: Vec<_> = youtube::search(&q).unwrap_or_default().into_iter().filter(|y| is_same_recording(t, y, true)).collect();
            ranked.sort_by(|a, b| copy_order(t, a, b));
            if let Some(y) = ranked.into_iter().next() {
                found = Some(y);
                break;
            }
        }
        println!("SC «{}» — {} ({:.0} s)\n   -> {}", t.title, t.artist_line(), t.duration_ms / 1000.0, found.map(|y| format!("{} — {} ({:.0} s) {}", y.artist_line(), y.title, y.duration_ms / 1000.0, y.id)).unwrap_or_else(|| "nothing".into()));
    }
}

/// An artist page (EVP_Q names the artist): which songs carry the "E" mark, and the
/// uncensored twin found for each one that does not — a censored song plays bleeped
#[test]
#[ignore]
fn net_artist_page_plays_uncensored() {
    init();
    let q = std::env::var("EVP_Q").unwrap_or_else(|_| "Kendrick Lamar".into());
    let found = youtube::search(&q).expect("search");
    let id = found.iter().flat_map(|t| t.artists.iter()).find(|a| a.id.starts_with("yta:UC")).map(|a| a.id.clone()).expect("artist");
    let a = youtube::artist(&id).expect("artist page");
    let st = crate::state::get();
    let r = crate::player::resolve::Resolver::new(crate::library::Library::new(st.data_dir.clone()), crate::offline::Offline::new(&st.data_dir));
    println!("{} ({id}): {} songs", a.name, a.tracks.len());
    for t in a.tracks.iter().take(12) {
        let twin = if t.explicit { None } else { r.uncensored_twin(t) };
        println!("   {} {} ({:.0} s){}", if t.explicit { "E" } else { " " }, t.title, t.duration_ms / 1000.0, twin.map(|x| format!("  -> uncensored {} ({:.0} s)", x.id, x.duration_ms / 1000.0)).unwrap_or_default());
    }
}

/// Every format SoundCloud lists for the songs of a query (EVP_Q), in the order they are tried,
/// with the quality each is shown as
#[test]
#[ignore]
fn net_soundcloud_formats_in_order() {
    init();
    let q = std::env::var("EVP_Q").unwrap_or_else(|_| "пошлая молли".into());
    let (tracks, _) = soundcloud::search(&q).expect("search");
    for t in tracks.iter().take(5) {
        println!("«{}» — {}", t.title, t.artist_line());
        for f in soundcloud::streams(&t.id).unwrap_or_default() {
            println!("   {:<11} {:<44} preset={:<12} quality={:<3} -> {}", f.protocol, f.mime, f.preset, f.quality, soundcloud::quality_of(&f));
        }
    }
}

/// What SoundCloud's adaptive ("abr") playlist holds: its variants and their bitrates
#[test]
#[ignore]
fn net_soundcloud_abr_playlist() {
    init();
    let (tracks, _) = soundcloud::search("пошлая молли молли").expect("search");
    let t = &tracks[0];
    for f in soundcloud::streams(&t.id).unwrap_or_default().into_iter().filter(|f| f.preset.starts_with("abr")) {
        match soundcloud::stream_url(&f) {
            Ok(s) => {
                let body = crate::services::http::get_text(&s.url).unwrap_or_else(|e| e);
                for l in body.lines().take(14) {
                    println!("   {}", if l.len() > 140 { &l[..140] } else { l });
                }
            }
            Err(e) => println!("   stream_url: {e}"),
        }
    }
}

/// Censored songs of a real library (APPDATA points at a copy of it): for each YouTube song with
/// no "E" mark, the uncensored twin that plays instead, or the explicit results that look like
/// the same song and were turned down (EVP_N songs, 60 by default)
#[test]
#[ignore]
fn net_library_uncensored_twins() {
    init();
    let st = crate::state::get();
    let lib = st.library.read().unwrap().clone();
    let mut seen = std::collections::HashSet::new();
    let songs: Vec<crate::model::Track> = st.history.lock().unwrap().entries.iter().map(|e| e.track.clone())
        .chain(lib.likes.iter().map(|l| l.track.clone()))
        .chain(lib.playlists.iter().flat_map(|p| p.items.iter().map(|i| i.track.clone())))
        .filter(|t| t.source == crate::model::Source::Youtube && seen.insert(t.id.clone()))
        .collect();
    let marked = songs.iter().filter(|t| t.explicit).count();
    println!("youtube songs {}, marked explicit {marked}", songs.len());
    let r = crate::player::resolve::Resolver::new(crate::library::Library::new(st.data_dir.clone()), crate::offline::Offline::new(&st.data_dir));
    let n = std::env::var("EVP_N").ok().and_then(|n| n.parse().ok()).unwrap_or(60);
    let (mut found, mut turned) = (0, 0);
    use crate::player::matching::{artist_score, search_query_for, simplify};
    for t in songs.iter().filter(|t| !t.explicit).take(n) {
        let started = std::time::Instant::now();
        let twin = r.uncensored_twin(t);
        let ms = started.elapsed().as_millis();
        if let Some(x) = twin {
            found += 1;
            println!("OK   {} - {} ({:.0}s) -> {} ({:.0}s) [{ms} ms]", t.artist_line(), t.title, t.duration_ms / 1000.0, x.title, x.duration_ms / 1000.0);
            continue;
        }
        let first = simplify(&t.title).split(' ').next().unwrap_or("").to_string();
        let near: Vec<String> = youtube::search(&search_query_for(t)).unwrap_or_default().into_iter().filter(|x| x.explicit && x.id != t.id && simplify(&x.title).contains(&first) && artist_score(t, x) > 0.0).map(|x| format!("{} - {} ({:.0}s)", x.artist_line(), x.title, x.duration_ms / 1000.0)).collect();
        if !near.is_empty() {
            turned += 1;
            println!("MISS {} - {} ({:.0}s) [{ms} ms]: {}", t.artist_line(), t.title, t.duration_ms / 1000.0, near.join(" ;; "));
        }
    }
    println!("twins {found}, turned down {turned}");
}

/// Which source a SoundCloud song really plays from: for the songs of each query (EVP_Q, several
/// with commas), the first way to play that gives two seconds of sound
#[test]
#[ignore]
fn net_soundcloud_stays_on_soundcloud() {
    init();
    let q = std::env::var("EVP_Q").unwrap_or_else(|_| "The Weeknd,Drake,Eminem,Billie Eilish,Daft Punk,phonk,hardtekk,kizaru".into());
    let st = crate::state::get();
    let r = crate::player::resolve::Resolver::new(crate::library::Library::new(st.data_dir.clone()), crate::offline::Offline::new(&st.data_dir));
    use crate::player::resolve::Resolve;
    let lines: Vec<Vec<(u8, String)>> = std::thread::scope(|s| {
        let hs: Vec<_> = q.split(',').map(|q| {
            let r = r.clone();
            s.spawn(move || {
                let (tracks, _) = soundcloud::search(q.trim()).expect("search");
                tracks.iter().take(5).map(|t| {
                    let started = Instant::now();
                    for c in r.clone().candidates(t, Arc::new(AtomicBool::new(false))) {
                        let Ok(c) = c else { continue };
                        if let Ok((peak, ..)) = decode_some(c.spec.clone(), 2.0) {
                            let (k, from) = match &c.via {
                                None => (0, "SoundCloud".to_string()),
                                Some(v) if v.source == crate::model::Source::Soundcloud => (1, format!("SC COPY {} — {} ({:.0}s)", v.artist_line(), v.title, v.duration_ms / 1000.0)),
                                Some(v) => (2, format!("YOUTUBE {} — {} ({:.0}s)", v.artist_line(), v.title, v.duration_ms / 1000.0)),
                            };
                            return (k, format!("{} — {} ({:.0}s){} -> {from} [{:?}, peak {peak:.2}, {:.1}s]", t.artist_line(), t.title, t.duration_ms / 1000.0, if t.preview { " PREVIEW" } else { "" }, c.quality, started.elapsed().as_secs_f32()));
                        }
                    }
                    (3, format!("{} — {} -> NOTHING", t.artist_line(), t.title))
                }).collect::<Vec<_>>()
            })
        }).collect();
        hs.into_iter().map(|h| h.join().unwrap()).collect()
    });
    let all: Vec<_> = lines.into_iter().flatten().collect();
    for (k, l) in &all {
        println!("{k} {l}");
    }
    let n = |k: u8| all.iter().filter(|x| x.0 == k).count();
    println!("SoundCloud {}, its other uploads {}, YouTube {}, nothing {}", n(0), n(1), n(2), n(3));
}

/// a song taken up again late in it plays from there: its address gives the song to the end
#[test]
#[ignore]
fn net_youtube_gives_songs_to_the_end() {
    init();
    for q in ["rick astley never gonna give you up", "luis fonsi despacito", "psy gangnam style", "queen bohemian rhapsody"] {
        let found = youtube::search(q).expect("search");
        let id = youtube::video_id_of(&found[0].id).unwrap().to_string();
        let d = youtube::resolve_audio(&id).expect("resolve");
        let late = found[0].duration_ms - 10_000.0;
        let (prod, mut cons) = rtrb::RingBuffer::<Block>::new(RING_BLOCKS);
        let dec = Decoder::start(Spec::Http { url: d.url.clone(), user_agent: Some(d.user_agent.to_string()) }, late, prod);
        let started = Instant::now();
        let first = loop {
            assert!(started.elapsed() < Duration::from_secs(30) && dec.track.error().is_none(), "{q}: {:?}", dec.track.error());
            match cons.pop() {
                Ok(b) => break b.pos as f64 * 1000.0 / dec.track.rate.load(Ordering::Relaxed) as f64,
                Err(_) => std::thread::sleep(Duration::from_millis(5)),
            }
        };
        println!("{q}: from {:.1} s of {:.1} in {:?}", first / 1000.0, found[0].duration_ms / 1000.0, started.elapsed());
        assert!((first - late).abs() < 100.0);
    }
}

/// whatever visitor id a start of the player happens to get, songs come whole
#[test]
#[ignore]
fn net_youtube_any_visitor_gets_whole_songs() {
    init();
    for i in 0..8 {
        youtube::start_anew();
        for id in ["kJQP7kiw5Fk", "JGwWNGJdvx8"] {
            let started = Instant::now();
            let d = youtube::resolve_audio(id).unwrap_or_else(|e| panic!("start {i}: {e}"));
            println!("start {i} {id}: itag {} in {:?}", d.itag, started.elapsed());
            assert!(d.user_agent.starts_with("Mozilla"));
            crate::media_server::google_gives_the_end(&d.url).unwrap();
        }
    }
}
