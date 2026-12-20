import { useCallback, useContext, useEffect, useRef, useState, type ReactNode } from "react";
import { navigate } from "../../../router";
import { RunContext } from "../routines";
import { getForm, postForm } from "../../../transport";

const KEY = (k: string) => `loki-form-${k}`;
function read<T>(key: string): { sig: string; value: T } | null {
  try { return JSON.parse(localStorage.getItem(KEY(key)) ?? "null"); } catch { return null; }
}
export function forget(key: string) {
  try { localStorage.removeItem(KEY(key)); } catch { /* private window */ }
}

/** What the person has typed, kept in this browser until it's saved. `sig` ties a draft to the notes it was made from. */
export function useDraft<T>(key: string, initial: () => T, sig = ""): [T, (next: T | ((cur: T) => T)) => void] {
  const [value, setValue] = useState<T>(() => {
    const d = read<T>(key);
    return d && d.sig === sig ? d.value : initial();
  });
  const set = useCallback((next: T | ((cur: T) => T)) => {
    setValue((cur) => {
      const v = typeof next === "function" ? (next as (c: T) => T)(cur) : next;
      try { localStorage.setItem(KEY(key), JSON.stringify({ sig, value: v })); } catch { /* private window */ }
      return v;
    });
  }, [key, sig]);
  return [value, set];
}

/** A short fingerprint of what the form was loaded with. */
export const signature = (x: unknown): string => {
  const s = JSON.stringify(x);
  let h = 0;
  for (let i = 0; i < s.length; i++) h = (Math.imul(h, 31) + s.charCodeAt(i)) | 0;
  return `${s.length}:${h}`;
};

export const errorText = (e: unknown) => String(e instanceof Error ? e.message : e);

/** Loads a form, and reloads it when `query` changes or after a save. */
export function useForm<T>(name: string, query: Record<string, string> = {}) {
  const [data, setData] = useState<T | null>(null);
  const [err, setErr] = useState("");
  const [turn, setTurn] = useState(0);
  const q = new URLSearchParams(query).toString();
  const latest = useRef(0);
  useEffect(() => {
    const me = ++latest.current;
    setData(null); setErr("");
    getForm<T>(name, q).then((d) => me === latest.current && setData(d)).catch((e) => me === latest.current && setErr(errorText(e)));
  }, [name, q, turn]);
  return { data, err, reload: () => setTurn((t) => t + 1) };
}

/** Runs one of a form's actions, keeping track of what's happening. */
export function useAction(name: string) {
  const [busy, setBusy] = useState("");
  const [err, setErr] = useState("");
  const [done, setDone] = useState<string[]>([]);
  const run = async <R,>(action: string, body: object): Promise<R | null> => {
    setBusy(action); setErr(""); if (action === "apply" || action === "save" || action === "file") setDone([]);
    try {
      const r = await postForm<R & { done?: string[] }>(name, { ...body, action });
      if (r.done) setDone(r.done);
      return r;
    } catch (e) {
      setErr(errorText(e));
      return null;
    } finally {
      setBusy("");
    }
  };
  return { busy, err, done, run, setErr };
}

export function Page({ title, command, extra, wide, children }: { title: string; command?: string; extra?: ReactNode; wide?: boolean; children: ReactNode }) {
  const run = useContext(RunContext);
  return (
    <div className={`loki-page rf ${wide ? "rf-wide" : ""}`}>
      <div className="loki-page-head">
        <h2>{title}</h2>
        <div className="rf-head">
          {extra}
          {command && <button type="button" className="loki-chipbtn" onClick={() => run(command)} title="Run the original routine as a conversation">Use chat instead</button>}
        </div>
      </div>
      {children}
    </div>
  );
}

export function Loading({ title, err }: { title: string; err: string }) {
  return <Page title={title}>{err ? <p className="tk-err" role="alert">{err}</p> : <p className="mx-meta">Reading your notes…</p>}</Page>;
}

export function Card({ title, children }: { title?: ReactNode; children: ReactNode }) {
  return <section className="mx-card">{title && <h3>{title}</h3>}{children}</section>;
}

export function Text({ label, value, onChange, rows = 2, hint, line }: { label: ReactNode; value: string; onChange: (v: string) => void; rows?: number; hint?: ReactNode; line?: boolean }) {
  return (
    <label className="rf-field">
      <span className="rf-label">{label}</span>
      {hint && <small className="mx-meta">{hint}</small>}
      {line ? <input type="text" value={value} onChange={(e) => onChange(e.target.value)} />
        : <textarea rows={Math.max(rows, Math.ceil(value.length / 60))} value={value} onChange={(e) => onChange(e.target.value)} />}
    </label>
  );
}

export function Choice({ label, options, value, onChange }: { label: string; options: (string | [string, string])[]; value: string; onChange: (v: string) => void }) {
  return (
    <div className="rf-choice" role="group" aria-label={label}>
      {options.map((o) => {
        const [v, text] = Array.isArray(o) ? o : [o, o];
        return <button type="button" key={v} className={`loki-chipbtn ${value === v ? "tk-go" : ""}`} aria-pressed={value === v} onClick={() => onChange(value === v ? "" : v)}>{text}</button>;
      })}
    </div>
  );
}

export function SaveBar({ label, busy, disabled, onSave, note, err, done }: { label: string; busy: string; disabled?: boolean; onSave: () => void; note?: ReactNode; err: string; done: string[] }) {
  return (
    <>
      {err && <p className="tk-err" role="alert">{err}</p>}
      {done.length > 0 && (
        <section className="mx-card rf-done" role="status">
          <h3>Done</h3>
          <ul>{done.map((d, i) => <li key={i} className={/^(STOPPED|NOT|Not |Skipped)|NOT done/.test(d) ? "tk-err" : ""}>{d}</li>)}</ul>
          <button type="button" className="loki-chipbtn" onClick={() => navigate("/")}>Home</button>
        </section>
      )}
      <div className="bi-acts">
        <button type="button" className="loki-chipbtn tk-go rf-save" disabled={busy !== "" || disabled} onClick={onSave}>{busy === "apply" || busy === "save" ? "Saving…" : label}</button>
        {note && <small className="mx-meta">{note}</small>}
      </div>
    </>
  );
}

/** Wikilinks, emphasis and bold removed, for showing a note line. */
export const plain = (s: string) => s.replace(/\[\[(?:[^\]|]*\|)?([^\]]*)\]\]/g, "$1").replace(/\*\(([^)]*)\)\*/g, "($1)").replace(/\*\*/g, "");
