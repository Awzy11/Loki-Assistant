import { useState } from "react";
import { extractApply, extractRun, type ExtractProposal, type ExtractSource } from "./transport";

type Row = ExtractProposal & { on: boolean };
const AREAS = ["", "Home", "School", "Self", "Tech"];

const ics = (s: string) => s.replace(/\\/g, "\\\\").replace(/;/g, "\\;").replace(/,/g, "\\,").replace(/\r?\n/g, "\\n");
const compact = (d: string, t = "") => d.replace(/-/g, "") + (t ? `T${t.replace(":", "")}00` : "");
function nextDay(d: string): string {
  const [y, m, day] = d.split("-").map(Number);
  return new Date(Date.UTC(y, m - 1, day + 1)).toISOString().slice(0, 10);
}
function icsFile(rows: Row[]): string {
  const stamp = new Date().toISOString().replace(/[-:]/g, "").replace(/\.\d+/, "");
  const ev = rows.filter((r) => r.date).map((r, i) => {
    const timed = r.kind === "event" && r.start;
    const endT = r.end || (r.start ? `${String((parseInt(r.start.slice(0, 2), 10) + 1) % 24).padStart(2, "0")}${r.start.slice(2)}` : "");
    return [
      "BEGIN:VEVENT", `UID:loki-${Date.now()}-${i}@loki`, `DTSTAMP:${stamp}`,
      timed ? `DTSTART:${compact(r.date, r.start)}` : `DTSTART;VALUE=DATE:${compact(r.date)}`,
      timed ? `DTEND:${compact(r.date, endT)}` : `DTEND;VALUE=DATE:${compact(nextDay(r.date))}`,
      `SUMMARY:${ics(r.kind === "action" ? `Due: ${r.title}` : r.title)}`,
      ...(r.place ? [`LOCATION:${ics(r.place)}`] : []),
      ...(r.next_action || r.note ? [`DESCRIPTION:${ics([r.next_action && `First step: ${r.next_action}`, r.note].filter(Boolean).join(" "))}`] : []),
      "END:VEVENT",
    ].join("\r\n");
  });
  return ["BEGIN:VCALENDAR", "VERSION:2.0", "PRODID:-//Loki//Extract//EN", ...ev, "END:VCALENDAR", ""].join("\r\n");
}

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
  const download = () => {
    const chosen = rows.filter((r) => r.on && r.date);
    const url = URL.createObjectURL(new Blob([icsFile(chosen)], { type: "text/calendar" }));
    const a = document.createElement("a");
    a.href = url;
    a.download = "loki-extract.ics";
    a.click();
    setTimeout(() => URL.revokeObjectURL(url), 2000);
  };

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
              <button type="button" className="loki-chipbtn" disabled={!rows.some((r) => r.on && r.date)} onClick={download} title="A calendar file for Google Calendar, Outlook or Apple Calendar">Download .ics</button>
            </div>
          )}
        </>
      )}
      {phase === "done" && (
        <>
          <h4>Done</h4>
          {results.map((r, i) => <p key={i} className="mx-meta">✓ {r}</p>)}
          <button type="button" className="loki-chipbtn" onClick={() => setPhase("review")}>Back to the list</button>
        </>
      )}
    </div>
  );
}
