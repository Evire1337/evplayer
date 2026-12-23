// Puts a like and a playlist into a running Tauri EvPlayer, the way its page keeps them
// (localStorage), over WebView2's debugging port. For test-upgrade.ps1.
const port = process.argv[2];
const sleep = (ms) => new Promise((r) => setTimeout(r, ms));

let page;
for (let i = 0; i < 90 && !page; i++) {
  try {
    const all = await (await fetch(`http://127.0.0.1:${port}/json`)).json();
    page = all.find((t) => t.type === "page" && /tauri\.localhost/.test(t.url) && !/overlay/.test(t.url));
  } catch {
    // not started yet
  }
  if (!page) await sleep(1000);
}
if (!page) throw new Error("the page never opened");

const ws = new WebSocket(page.webSocketDebuggerUrl);
await new Promise((ok, no) => ((ws.onopen = ok), (ws.onerror = no)));
let id = 0;
const run = (expression) =>
  new Promise((ok, no) => {
    const n = ++id;
    const on = (e) => {
      const m = JSON.parse(e.data);
      if (m.id !== n) return;
      ws.removeEventListener("message", on);
      const bad = m.error ?? m.result.exceptionDetails;
      if (bad) no(new Error(JSON.stringify(bad)));
      else ok(m.result.result.value);
    };
    ws.addEventListener("message", on);
    ws.send(JSON.stringify({ id: n, method: "Runtime.evaluate", params: { expression, awaitPromise: true, returnByValue: true } }));
  });

await sleep(5000); // the page has written its own first values
const track = (n, title) => ({ id: `sc:${n}`, source: "soundcloud", title, artists: [{ id: "a", name: "Tester" }], durationMs: 200000 });
const now = new Date().toISOString();
const state = {
  likes: [{ track: track(1, "Upgrade test like"), addedAt: now }],
  playlists: [{ id: "p1", title: "Upgrade test playlist", createdAt: now, updatedAt: now, items: [{ id: "i1", track: track(2, "Песня из плейлиста"), addedAt: now }] }],
};
await run(`localStorage.setItem("evplayer.library.v1", ${JSON.stringify(JSON.stringify({ state, version: 0 }))})`);
await run(`localStorage.setItem("evplayer.upgrade-test", "1")`);
await sleep(12000); // Chromium writes localStorage to the disk a few seconds later
const kept = await run(`localStorage.getItem("evplayer.library.v1")`);
if (!kept.includes("Upgrade test playlist")) throw new Error("the page wrote over the library");
console.log("ok: a like and a playlist are in the old player");
ws.close();
process.exit(0);
