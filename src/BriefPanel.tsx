import { useEffect, useRef, useState } from "react";
import { Markdown } from "./Blocks";
import { RailIcon } from "./Rail";
import { getBrief, makeBrief, type DailyBrief } from "./transport";

/** Splits the brief into its opening lines and `## ` sections. */
function sections(md: string): { lede: string; parts: { title: string; body: string }[] } {
  const chunks = md.split(/^## /m);
  const lede = chunks.shift()?.trim() ?? "";
  return { lede, parts: chunks.map((c) => { const nl = c.indexOf("\n"); return { title: (nl < 0 ? c : c.slice(0, nl)).trim(), body: nl < 0 ? "" : c.slice(nl + 1).trim() }; }) };
}

const OPEN = ["Today", "Deadlines"];

/** Home's daily brief: the morning rundown the local model writes at 0530, with its audio. */


const SPEEDS = [1, 1.25, 1.5, 2];
const clock = (s: number) => (Number.isFinite(s) ? `${Math.floor(s / 60)}:${String(Math.floor(s % 60)).padStart(2, "0")}` : "–:––");

/** The brief's audio in the app's style: the browser's own controls can't be themed. */
function BriefPlayer({ src }: { src: string }) {
  const a = useRef<HTMLAudioElement>(null);
  const [playing, setPlaying] = useState(false);
  const [t, setT] = useState(0);
  const [dur, setDur] = useState(NaN);
  const [speed, setSpeed] = useState(1);
  const [err, setErr] = useState(false);
  const toggle = () => {
    const el = a.current;
    if (!el) return;
    if (el.paused) void el.play().catch(() => setErr(true));
    else el.pause();
  };
  const nextSpeed = () => {
    const s = SPEEDS[(SPEEDS.indexOf(speed) + 1) % SPEEDS.length];
    setSpeed(s);
    if (a.current) a.current.playbackRate = s;
  };
  const pct = dur > 0 ? (t / dur) * 100 : 0;
  return (
    <div className={`bp${playing ? " on" : ""}`}>
      <audio
        ref={a}
        src={src}
        preload="metadata"
        onPlay={() => { setPlaying(true); setErr(false); }}
        onPause={() => setPlaying(false)}
        onEnded={() => setPlaying(false)}
        onTimeUpdate={(e) => setT(e.currentTarget.currentTime)}
        onLoadedMetadata={(e) => setDur(e.currentTarget.duration)}
        onError={() => setErr(true)}
      />
      <button type="button" className="bp-play" onClick={toggle} aria-label={playing ? "Pause" : "Play"}>
        <svg width="14" height="14" viewBox="0 0 24 24" aria-hidden="true" fill="currentColor">
          {playing ? <path d="M6 4h4v16H6zM14 4h4v16h-4z" /> : <path d="M7 4l13 8-13 8z" />}
        </svg>
      </button>
      <span className="bp-time">{clock(t)}</span>
      <input
        className="bp-seek"
        type="range"
        min={0}
        max={dur > 0 ? dur : 0}
        step={0.5}
        value={t}
        style={{ "--bp-pct": `${pct}%` } as React.CSSProperties}
        onChange={(e) => { const v = Number(e.target.value); setT(v); if (a.current) a.current.currentTime = v; }}
        aria-label="Seek"
      />
      <span className="bp-time">{err ? "error" : clock(dur)}</span>
      <button type="button" className="bp-speed" onClick={nextSpeed} title="Playback speed">{speed}×</button>
    </div>
  );
}

export default function BriefPanel({ today }: { today: string }) {
  const [b, setB] = useState<DailyBrief | null | undefined>(undefined);
  const [busy, setBusy] = useState(false);
  const load = () => getBrief(today || undefined).then((x) => { setB(x); return x; }).catch(() => { setB(null); return null; });
  useEffect(() => { void load(); }, [today]); // eslint-disable-line react-hooks/exhaustive-deps
  const working = busy || (b && (b.status === "writing" || b.status === "voicing"));
  useEffect(() => {
    if (!working) return;
    const t = setInterval(() => { void load().then((x) => { if (x && x.status !== "writing" && x.status !== "voicing") setBusy(false); }); }, 8000);
    return () => clearInterval(t);
  }, [working]); // eslint-disable-line react-hooks/exhaustive-deps

  async function regenerate() {
    setBusy(true);
    try { await makeBrief(); } catch { setBusy(false); }
  }
  const stale = b && today && b.date !== today;
  const doc = b?.markdown ? sections(b.markdown) : null;
  return (
    <section className="panel brief">
      <header className="panel-h">
        <RailIcon name="today" size={15} />Daily brief{b && <span className="panel-h-n">{b.date}{stale ? " · yesterday's" : ""}</span>}
        <span className="panel-h-act">
          <button type="button" onClick={() => void regenerate()} disabled={!!working} title="Write a fresh brief now">{working ? (b?.status === "voicing" ? "Recording audio…" : "Writing…") : "↻"}</button>
        </span>
      </header>
      <div className="brief-body">
        {b === undefined && <p className="mx-meta">Loading…</p>}
        {b === null && <p className="mx-meta">No brief yet. It's written each morning at 0530, or press ↻.</p>}
        {doc && (
          <>
            {b?.audio_url && <BriefPlayer src={b.audio_url} />}
            {doc.lede && <p className="brief-lede">{doc.lede}</p>}
            <div className="brief-parts">
              {doc.parts.map((p) => (
                <details key={p.title} className="brief-part" open={OPEN.includes(p.title)}>
                  <summary>{p.title}</summary>
                  <Markdown text={p.body} />
                </details>
              ))}
            </div>
          </>
        )}
        {b?.error && <p className="mx-meta">Note: {b.error}</p>}
      </div>
    </section>
  );
}
