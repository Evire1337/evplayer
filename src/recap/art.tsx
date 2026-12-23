import type { CSSProperties } from "react";
import type { CharacterId } from "./recap";

// The drawings of the recap: the snail's shell from the logo, a clock face, rings around the
// artist, and a sign for every character. Every moving part is an <svg> of its own, so the
// graphics card turns it as a picture instead of the page drawing it again each frame.

/**
 * The shell: a spiral band that narrows towards the middle, in a box of 1000 by 1000. The
 * saved picture draws the same outline.
 */
export function shellPath(turns = 3): string {
  const steps = 120 * turns;
  const end = turns * Math.PI * 2;
  /** every turn inwards is this many times smaller */
  const shrink = Math.log(2) / (Math.PI * 2);
  const outer: string[] = [];
  const inner: string[] = [];
  for (let i = 0; i <= steps; i++) {
    const angle = (end * i) / steps;
    const radius = 490 * Math.exp(-shrink * angle);
    // the opening of the shell comes to a point
    const width = 0.34 * Math.min(1, (i / steps) * 5 + 0.02);
    const point = (r: number) => `${(500 + r * Math.cos(angle)).toFixed(1)} ${(500 + r * Math.sin(angle)).toFixed(1)}`;
    outer.push(point(radius));
    inner.push(point(radius * (1 - width)));
  }
  return `M${outer.join("L")}L${inner.reverse().join("L")}Z`;
}

const SHELL = shellPath();

export function Shell({ className = "", style }: { className?: string; style?: CSSProperties }) {
  return (
    <svg className={`recap-shell ${className}`} style={style} viewBox="0 0 1000 1000" aria-hidden="true">
      <path d={SHELL} fill="currentColor" />
    </svg>
  );
}

/** three rings of clock marks turning at different speeds */
export function Dial() {
  return (
    <span className="recap-dial" aria-hidden="true">
      {[
        { r: 96, dash: "0.6 4.43", width: 7 },
        { r: 78, dash: "0.5 7.67", width: 11 },
        { r: 58, dash: "14 16.37", width: 2.5 },
      ].map(({ r, dash, width }, i) => (
        <svg key={r} viewBox="0 0 208 208" style={{ "--turn": `${[90, 60, 34][i]}s`, "--from": i % 2 ? "360deg" : "0deg", "--to": i % 2 ? "0deg" : "360deg" } as CSSProperties}>
          <circle cx="104" cy="104" r={r} fill="none" stroke="currentColor" strokeWidth={width} strokeDasharray={dash} />
        </svg>
      ))}
    </span>
  );
}

/** a ring that is full as far as the share goes */
export function ShareRing({ share }: { share: number }) {
  const length = 2 * Math.PI * 97;
  return (
    <svg className="recap-ring" viewBox="0 0 200 200" aria-hidden="true">
      <circle cx="100" cy="100" r="97" fill="none" stroke="currentColor" strokeWidth="2.5" opacity="0.2" />
      <circle cx="100" cy="100" r="97" fill="none" stroke="currentColor" strokeWidth="5" strokeLinecap="round" strokeDasharray={`${Math.max(0.5, Math.min(1, share) * length)} ${length}`} transform="rotate(-90 100 100)" />
    </svg>
  );
}

const range = (n: number) => Array.from({ length: n }, (_, i) => i);
const around = (r: number, turn: number): [number, number] => [100 + r * Math.cos(turn * Math.PI * 2), 100 + r * Math.sin(turn * Math.PI * 2)];

const STARS: Array<[number, number, number]> = [[22, 128, 4], [52, 78, 6], [86, 112, 3.5], [112, 42, 8], [146, 86, 4.5], [176, 34, 5], [132, 150, 6], [70, 168, 4], [182, 136, 3.5]];

function wave(y: number, height: number): string {
  return `M4 ${y}q8 ${-height} 16 0${"t16 0".repeat(11)}`;
}

/** a sign for the character: the song going round, planets round one star, a long road of waves… */
export function CharacterSign({ id }: { id: CharacterId }) {
  if (id === "repeat") return <Shell className="recap-sign is-turning" />;
  return (
    <svg className={`recap-sign${id === "fan" || id === "lover" ? " is-turning" : ""}`} viewBox="0 0 200 200" fill="none" stroke="currentColor" strokeWidth="3" strokeLinecap="round" aria-hidden="true">
      {id === "fan" && (
        <>
          <circle cx="100" cy="100" r="26" fill="currentColor" stroke="none" />
          {[46, 68, 92].map((r, i) => {
            const [x, y] = around(r, [0.1, 0.55, 0.82][i]);
            return (
              <g key={r}>
                <circle cx="100" cy="100" r={r} opacity={0.45} strokeWidth="1.5" />
                <circle cx={x} cy={y} r={[6, 8, 5][i]} fill="currentColor" stroke="none" />
              </g>
            );
          })}
        </>
      )}
      {id === "marathon" && range(7).map((i) => <path key={i} d={wave(28 + i * 24, 8 + i * 3)} opacity={0.3 + i * 0.11} strokeWidth={2 + i * 0.5} />)}
      {id === "explorer" && (
        <>
          <path d={`M${STARS.slice(0, 6).map(([x, y]) => `${x} ${y}`).join("L")}M146 86L132 150L70 168M132 150L182 136`} opacity="0.4" strokeWidth="1.5" />
          {STARS.map(([x, y, r]) => <circle key={x} cx={x} cy={y} r={r} fill="currentColor" stroke="none" />)}
        </>
      )}
      {id === "daily" && range(49).map((i) => <circle key={i} cx={22 + (i % 7) * 26} cy={22 + Math.floor(i / 7) * 26} r={5 + ((i * 5) % 4) * 1.6} fill="currentColor" stroke="none" opacity={0.55 + ((i * 3) % 5) * 0.1} />)}
      {id === "lover" && range(8).map((i) => {
        const [x, y] = around(42, i / 8);
        return <circle key={i} cx={x} cy={y} r="42" fill="currentColor" fillOpacity="0.1" strokeWidth="1.8" />;
      })}
    </svg>
  );
}
