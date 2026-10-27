import { useState } from "react";
import { extractApply, extractRun, type ExtractProposal, type ExtractSource } from "./transport";

type Row = ExtractProposal & { on: boolean };
const AREAS = ["", "Home", "School", "Self", "Tech"];

/** Obsidian's own link to the calendar note, so you can open it straight after adding. */
const EVENTS_URL = "obsidian://open?vault=Obsidian%20Vault&file=" + encodeURIComponent("60 - MOCs/Upcoming Events");

/** Find action items and events in a message or any text, review them, then add only what you approve. */
export default function ExtractPanel({ source }: { source: ExtractSource }) {
  const [phase, setPhase] = useState<"idle" | "loading" | "review" | "applying" | "done">("idle");
  const [rows, setRows] = useState<Row[]>([]);
  const [meta, setMeta] = useState({ key: "", label: "", link: "", seen: false });
  const [results, setResults] = useState<string[]>([]);
  const [error, setError] = useState("");

  async function run() {
    setPhase("loading");
    setError("");
    try {
      const r = await extractRun(source);
      setMeta({ key: r.key, label: r.label, link: r.link, seen: r.seen });
      setRows(r.proposals.map((p) => ({ ...p, on: true })));
      setPhase("review");
    } catch (e) {
      setError(String(e));
      setPhase("idle");
    }
  }
  async function apply() {
    const chosen = rows.filter((r) => r.on);
    if (!chosen.length) return;
    setPhase("applying");
    try {
      setResults(await extractApply(meta.key, meta.label, meta.link, chosen.map(({ on: _on, ...p }) => p)));
      setPhase("done");
    } catch (e) {
      setError(String(e));
      setPhase("review");
    }
  }
  const edit = (i: number, patch: Partial<Row>) => setRows((rs) => rs.map((r, k) => (k === i ? { ...r, ...patch } : r)));
  return (
    <div className="ex-panel">
      {phase === "idle" && (
        <button type="button" className="loki-chipbtn" onClick={() => void run()}>⤓ Extract action items and events</button>
      )}
      {phase === "loading" && <p className="mx-meta">Reading with the local model…</p>}
      {error && <p className="loki-error">{error}</p>}
      {(phase === "review" || phase === "applying") && (
        <>
          <h4>Proposed from {meta.label}</h4>
          {meta.seen && <p className="mx-meta">You already added items from this once. Anything already in Upcoming Events is skipped.</p>}
          {rows.length === 0 && <p className="mx-meta">No action items or dated events found.</p>}
          {rows.map((r, i) => (
            <div key={i} className={`ex-item ${r.on ? "" : "off"}`}>
              <input type="checkbox" checked={r.on} onChange={(e) => edit(i, { on: e.target.checked })} aria-label="Include" />
              <div className="ex-fields">
                <span className="mx-chip">{r.kind === "action" ? "Action" : "Event"}</span>
                <input className="ex-title" value={r.title} onChange={(e) => edit(i, { title: e.target.value })} aria-label="Title" />
                <label>{r.kind === "action" ? "Due" : "Date"} <input type="date" value={r.date} onChange={(e) => edit(i, { date: e.target.value })} /></label>
                {r.kind === "event" && (
                  <>
                    <label>From <input type="time" value={r.start} onChange={(e) => edit(i, { start: e.target.value })} /></label>
                    <label>To <input type="time" value={r.end} onChange={(e) => edit(i, { end: e.target.value })} /></label>
                    <label>Place <input value={r.place} onChange={(e) => edit(i, { place: e.target.value })} /></label>
                  </>
                )}
                {r.kind === "action" && (
                  <>
                    <label>First step <input className="ex-wide" value={r.next_action} onChange={(e) => edit(i, { next_action: e.target.value })} /></label>
                    <label>Area <select value={r.area} onChange={(e) => edit(i, { area: e.target.value })}>{AREAS.map((a) => <option key={a} value={a}>{a || "unsure"}</option>)}</select></label>
                  </>
                )}
                <small className="mx-meta">{r.kind === "action" && !r.date ? "No date: goes to 00 - Inbox for triage." : "Goes into Upcoming Events on that date."}</small>
              </div>
            </div>
          ))}
          {rows.length > 0 && (
            <div className="mx-viewer-actions">
              <button type="button" className="loki-chipbtn" disabled={phase === "applying" || !rows.some((r) => r.on)} onClick={() => void apply()}>{phase === "applying" ? "Adding…" : "Add selected to Loki"}</button>
            </div>
          )}
        </>
      )}
      {phase === "done" && (
        <>
          <h4>Done</h4>
          {results.map((r, i) => <p key={i} className="mx-meta">✓ {r}</p>)}
          <div className="mx-viewer-actions">
            {results.some((r) => r.includes("Upcoming Events")) && <a className="loki-chipbtn" href={EVENTS_URL}>Open Upcoming Events ↗</a>}
            <button type="button" className="loki-chipbtn" onClick={() => setPhase("review")}>Back to the list</button>
          </div>
        </>
      )}
    </div>
  );
}
