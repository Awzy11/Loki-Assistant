import { useEffect, useState } from "react";
import { Details } from "./dash";
import { decideMemory, getMemory, getTalkLog, type MemoryEntry, type TalkDay } from "./transport";

/** Memory with marks: rules in your words, goals, and guesses. Inferred ones wait for a yes; the dated log lists what you
 *  talked through. Summary line first; the lists are folded (UI rules 2 and 3). "Not now" is free: an unanswered guess stays. */
export default function MemoryMarks() {
  const [entries, setEntries] = useState<MemoryEntry[]>([]);
  const [days, setDays] = useState<TalkDay[]>([]);
  const [editing, setEditing] = useState<{ id: string; text: string } | null>(null);
  const [error, setError] = useState<string | null>(null);
  const load = () => {
    getMemory().then(setEntries).catch((e) => setError(String(e)));
    getTalkLog(14).then(setDays).catch(() => {});
  };
  useEffect(load, []);
  const act = (id: string, action: "yes" | "no" | "edit", text = "") => decideMemory(id, action, text).then(() => { setEditing(null); load(); }).catch((e) => setError(String(e)));

  const inferred = entries.filter((e) => e.mark === "inferred");
  const confirmed = entries.filter((e) => e.mark === "confirmed");
  const row = (e: MemoryEntry) => (
    <li key={e.id} className="mm-row">
      <span className="tp-state">{e.kind}</span>
      {editing?.id === e.id ? (
        <span className="mm-edit">
          <input type="text" value={editing.text} onChange={(x) => setEditing({ id: e.id, text: x.target.value })} />
          <button type="button" className="loki-chipbtn" onClick={() => void act(e.id, "edit", editing.text)}>Save in my words</button>
          <button type="button" className="loki-chipbtn" onClick={() => setEditing(null)}>Cancel</button>
        </span>
      ) : (
        <span className="mm-text">{e.text}</span>
      )}
      {editing?.id !== e.id && (
        <span className="mm-acts">
          {e.mark === "inferred" && <button type="button" className="loki-chipbtn" onClick={() => void act(e.id, "yes")}>Yes</button>}
          <button type="button" className="loki-chipbtn" onClick={() => setEditing({ id: e.id, text: e.text })}>Edit</button>
          <button type="button" className="loki-chipbtn" onClick={() => void act(e.id, "no")}>{e.mark === "inferred" ? "No" : "Remove"}</button>
        </span>
      )}
    </li>
  );
  return (
    <div className="loki-lessons">
      <h2>Memory</h2>
      <p className="loki-breach-status">
        {confirmed.length} confirmed{inferred.length > 0 ? ` · ${inferred.length} guess${inferred.length === 1 ? "" : "es"} waiting for your yes` : ""}
      </p>
      {inferred.length > 0 && <ul className="mm-list">{inferred.map(row)}</ul>}
      <Details id="memory-confirmed" label="Rules and goals you confirmed">
        {confirmed.length === 0 ? <p className="loki-lessons-hint">Nothing yet. Tell Loki a rule or a goal in chat and it keeps it here in your words.</p> : <ul className="mm-list">{confirmed.map(row)}</ul>}
      </Details>
      <Details id="memory-log" label="What we talked through">
        {days.length === 0 ? <p className="loki-lessons-hint">No conversations in the last two weeks.</p> : days.map((d) => (
          <div key={d.date} className="mm-day">
            <div className="tp-meta">{d.date}</div>
            <ul className="mm-list">{d.talks.map((t) => <li key={t.session_id}><a href={`/chat/${encodeURIComponent(t.session_id)}`}>{t.title || "Conversation"}</a>{t.task ? <span className="mm-tag"> · Task · {t.space ?? "General"}</span> : null}{t.summary ? ` · ${t.summary}` : ""}</li>)}</ul>
          </div>
        ))}
      </Details>
      {error && <div className="loki-error">{error}</div>}
    </div>
  );
}
