import { useCallback, useEffect, useState } from "react";
import { getRecordings, recordingAction, type Recording } from "../../transport";

const mins = (s?: number | null) => (s ? (s >= 3600 ? `${Math.floor(s / 3600)}h ${Math.round((s % 3600) / 60)}m` : `${Math.max(1, Math.round(s / 60))} min`) : "");
const when = (at: string) => {
  const d = new Date(at.replace(" ", "T"));
  return Number.isNaN(d.getTime()) ? at : d.toLocaleString([], { weekday: "short", month: "short", day: "numeric", hour: "numeric", minute: "2-digit" });
};

/** Home-dashboard card: recordings waiting for transcription, with rename, title suggestions and status. */
export default function RecordingsCard({ onAsk }: { onAsk: (prompt: string) => void }) {
  const [recs, setRecs] = useState<Recording[] | null>(null);
  const [editing, setEditing] = useState<string | null>(null);
  const [draft, setDraft] = useState("");
  const [err, setErr] = useState<string | null>(null);

  const load = useCallback(() => {
    getRecordings().then((r) => setRecs(r.recordings)).catch(() => setRecs([]));
  }, []);
  // Poll faster while something is transcribing. Depends on the busy flag, not the list: every fetch makes a new
  // list, and depending on it refetched immediately in a loop (~23 requests/second, 2026-12-10).
  const busy = !!recs?.some((r) => r.status === "queued" || r.status === "transcribing");
  useEffect(() => { load(); }, [load]);
  useEffect(() => {
    const t = setInterval(load, busy ? 15000 : 60000);
    return () => clearInterval(t);
  }, [load, busy]);

  const act = (id: string, action: string, title = "") => {
    setErr(null);
    recordingAction(id, action, title).then(load).catch((e) => setErr(String(e.message ?? e).slice(0, 160)));
  };

  // Finished recordings live in the Library; Home only shows what still needs a hand.
  const shown = (recs ?? []).filter((r) => r.status !== "done");
  if (recs !== null && shown.length === 0) return null;
  const waiting = shown.filter((r) => r.status === "held").length;

  return (
    <section className="hd-card hd-recs">
      <header>
        <h3>Recordings{waiting ? ` · ${waiting} waiting` : ""}</h3>
      </header>
      {recs === null && <p className="hd-empty">Loading…</p>}
      <ul className="hd-reclist">
        {shown.map((r) => (
          <li key={r.id} className={`rec-${r.status}`}>
            {editing === r.id ? (
              <form className="hd-rec-edit" onSubmit={(e) => { e.preventDefault(); act(r.id, "rename", draft); setEditing(null); }}>
                <input autoFocus value={draft} onChange={(e) => setDraft(e.target.value)} aria-label="Recording title" onKeyDown={(e) => e.key === "Escape" && setEditing(null)} />
                <button type="submit" className="loki-chipbtn" disabled={!draft.trim()}>Save</button>
                <button type="button" className="loki-chipbtn" onClick={() => setEditing(null)}>Cancel</button>
              </form>
            ) : (
              <div className="hd-rec-head">
                <b>{r.title}</b>
                {r.status !== "done" && (
                  <button type="button" className="hd-rec-rename" aria-label={`Rename ${r.title}`} title="Rename" onClick={() => { setDraft(r.title); setEditing(r.id); }}>✎</button>
                )}
              </div>
            )}
            <small>{when(r.recorded_at)}{r.duration_s ? ` · ${mins(r.duration_s)}` : ""}</small>
            {r.suggested_title && r.status !== "done" && editing !== r.id && (
              <div className="hd-rec-suggest">
                From your schedule: <b>{r.suggested_title}</b>
                <button type="button" className="loki-chipbtn" onClick={() => act(r.id, "accept_suggestion")}>Use</button>
                <button type="button" className="loki-chipbtn" onClick={() => act(r.id, "reject_suggestion")}>Keep mine</button>
              </div>
            )}
            <div className="hd-rec-actions">
              {r.status === "held" && (
                <>
                  <button type="button" className="loki-ui-primary" onClick={() => act(r.id, "transcribe")}>Transcribe</button>
                  <button type="button" className="loki-chipbtn" onClick={() => confirm(`Delete "${r.title}"? The audio is removed.`) && act(r.id, "dismiss")}>Dismiss</button>
                </>
              )}
              {(r.status === "queued" || r.status === "transcribing") && <span className="hd-rec-busy">{r.status === "queued" ? "Queued…" : "Transcribing on the GPU box…"}</span>}
              {r.status === "failed" && (
                <>
                  <span className="hd-rec-fail" title={r.error ?? ""}>Failed</span>
                  <button type="button" className="loki-chipbtn" onClick={() => act(r.id, "transcribe")}>Retry</button>
                  <button type="button" className="loki-chipbtn" onClick={() => confirm(`Delete "${r.title}"?`) && act(r.id, "dismiss")}>Dismiss</button>
                </>
              )}
              {r.status === "done" && r.vault_path && (
                <>
                  <span className="hd-rec-done">✓ Transcribed</span>
                  <button type="button" className="loki-chipbtn" onClick={() => onAsk(`Summarize the transcript [[${r.vault_path!.replace(/\.md$/, "")}]] and fill in its Summary section.`)}>Summarize</button>
                </>
              )}
            </div>
          </li>
        ))}
      </ul>
      {err && <p className="hd-rec-fail">{err}</p>}
    </section>
  );
}
