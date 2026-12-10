import { useEffect, useState } from "react";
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

// The desktop app's WebKitGTK aborts its renderer when an <audio> element exists and GStreamer has no audio sink
// (gst-plugins-good missing, 2026-12-10). So in the desktop app the brief plays in the system's player instead.
const inDesktopApp = typeof window !== "undefined" && "__TAURI_INTERNALS__" in window;
async function playOutside(rel: string) {
  const url = new URL(rel, window.location.href).toString();
  try {
    const { openUrl } = await import("@tauri-apps/plugin-opener");
    await openUrl(url);
  } catch {
    window.open(url, "_blank");
  }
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
            {b?.audio_url &&
              (inDesktopApp ? (
                <button type="button" className="loki-chipbtn brief-play" onClick={() => playOutside(b.audio_url!)}>▶ Play audio brief</button>
              ) : (
                <audio className="brief-audio" controls preload="none" src={b.audio_url} />
              ))}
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
