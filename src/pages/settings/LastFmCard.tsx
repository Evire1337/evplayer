import { useCallback, useEffect, useState } from "react";
import type { LastFmStatus } from "@/platform/api";
import { formatCount } from "@/ui/format";
import { toast } from "@/ui/toasts";
import { IconPlug, IconUser } from "@/ui/components/Icons";
import { Pill } from "./parts";

/** how often the card looks whether the browser has answered */
const LOOK_MS = 1500;

// Settings → Services: Last.fm (shared/src/lastfm.rs keeps the sign-in and the songs that wait)
export default function LastFmCard() {
  const api = window.evplayer?.lastfm;
  const [status, setStatus] = useState<LastFmStatus | null>(null);
  const [key, setKey] = useState("");
  const [secret, setSecret] = useState("");
  const look = useCallback(async () => setStatus((await api?.status()) ?? null), [api]);
  useEffect(() => {
    void look();
  }, [look]);
  const signingIn = status?.signingIn ?? false;
  useEffect(() => {
    if (!signingIn) return;
    const timer = setInterval(() => void look(), LOOK_MS);
    return () => clearInterval(timer);
  }, [signingIn, look]);
  if (!api || !status) return null;

  const run = async (what: Promise<void>) => {
    try {
      await what;
    } catch (e) {
      toast(typeof e === "string" ? e : "Не удалось сохранить", "error");
    }
    await look();
  };

  return (
    <section className="svc-card">
      <div className="svc-head">
        <span className="svc-badge" style={{ "--c": "#d51007" } as React.CSSProperties} aria-hidden="true">L</span>
        <span className="svc-head-text">
          <span className="svc-name">Last.fm</span>
          <span className="muted small">Прослушанные песни записываются в ваш профиль Last.fm</span>
        </span>
        <Pill tone={status.name ? "ok" : "off"}>{status.name ? "подключён" : "не подключён"}</Pill>
      </div>
      {status.name ? (
        <div className="svc-account">
          <span className="svc-avatar"><IconUser size={22} /></span>
          <span className="svc-account-text">
            <strong data-no-translate>{status.name}</strong>
            <span className="muted small">{status.waiting ? <>ждут отправки: <b>{formatCount(status.waiting)}</b></> : "всё отправлено"}</span>
          </span>
          <button type="button" className="btn ghost" onClick={() => void run(api.signOut())}>Выйти</button>
        </div>
      ) : (
        <>
          {!status.builtIn && !status.ready && (
            <>
              <p className="muted small">Нужен свой ключ: откройте last.fm/api/account/create, впишите любое название и скопируйте сюда API key и Shared secret. Это бесплатно и делается один раз.</p>
              <div className="svc-actions">
                <input value={key} onChange={(e) => setKey(e.target.value)} placeholder="API key" spellCheck={false} aria-label="API key" />
                <input value={secret} onChange={(e) => setSecret(e.target.value)} placeholder="Shared secret" type="password" spellCheck={false} aria-label="Shared secret" />
                <button type="button" className="btn" disabled={!key.trim() || !secret.trim()} onClick={() => void run(api.setKeys(key, secret))}>Сохранить</button>
              </div>
            </>
          )}
          {status.ready && (
            <div className="svc-actions">
              <button type="button" className="btn primary" disabled={signingIn} onClick={() => void run(api.signIn())}><IconPlug size={16} /> {signingIn ? "Жду вход в браузере…" : "Войти"}</button>
              {signingIn && <button type="button" className="btn ghost" onClick={() => void run(api.signOut())}>Отмена</button>}
              {!status.builtIn && !signingIn && <button type="button" className="btn ghost" onClick={() => void run(api.setKeys("", ""))}>Другой ключ</button>}
            </div>
          )}
        </>
      )}
      {status.error && <p className="small" style={{ color: "var(--danger, #ff6b6b)" }}>{status.error}</p>}
    </section>
  );
}
