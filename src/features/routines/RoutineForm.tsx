import { useContext, useEffect, useRef, useState } from "react";
import { navigate } from "../../router";
import { RunContext } from "./routines";
import { draftRoutineField, getRoutineForm, saveRoutineForm, type FormBlock, type FormCheck, type FormValues, type RoutineFormData, type RoutineKind } from "../../transport";

const SAVE_KEY = (k: RoutineKind, date: string) => `loki-form-${k}-${date}`;
type Edits = Partial<FormValues>;
type DraftField = "gratitude" | "watch_for" | "strive_for" | "day_in_brief" | "tomorrow_watch" | "tomorrow_strive";

/** Minutes after midnight a focus/event time starts at ("1700", "17:00", "1700–1900", "5:30 PM"); null if it has none. */
function startMinutes(time: string): number | null {
  const four = /^\s*(\d{3,4})\b/.exec(time);
  if (four) { const v = Number(four[1]); return Math.floor(v / 100) < 24 && v % 100 < 60 ? Math.floor(v / 100) * 60 + (v % 100) : null; }
  const m = /^\s*(\d{1,2})(?::(\d{2}))?\s*([ap])?\.?m?\.?/i.exec(time);
  if (!m) return null;
  let h = Number(m[1]);
  const min = Number(m[2] ?? 0);
  if (m[3]) { h = h % 12 + (m[3].toLowerCase() === "p" ? 12 : 0); }
  return h < 24 && min < 60 ? h * 60 + min : null;
}

function clock(d: Date): string {
  const h = d.getHours();
  return `${h % 12 === 0 ? 12 : h % 12}:${String(d.getMinutes()).padStart(2, "0")} ${h < 12 ? "AM" : "PM"}`;
}

function localDate(d: Date): string {
  return `${d.getFullYear()}-${String(d.getMonth() + 1).padStart(2, "0")}-${String(d.getDate()).padStart(2, "0")}`;
}

function load(key: string): Edits {
  try { return JSON.parse(localStorage.getItem(key) ?? "{}") as Edits; } catch { return {}; }
}

/** The morning and evening routines as a form. Loki writes the note in code; only the marked fields can be drafted by the local model,
 *  and nothing is written until you save. Answers you haven't saved stay in this browser. */
export default function RoutineForm({ kind }: { kind: RoutineKind }) {
  const [date, setDate] = useState(() => new URLSearchParams(window.location.search).get("date") ?? "");
  const [data, setData] = useState<RoutineFormData | null>(null);
  const [edits, setEdits] = useState<Edits>({});
  const [ai, setAi] = useState<Partial<Record<DraftField, "busy" | "drafted" | "none">>>({});
  const [busy, setBusy] = useState(false);
  const [done, setDone] = useState<string[]>([]);
  const [err, setErr] = useState("");
  const asked = useRef(new Set<DraftField>());
  const live = useRef<{ values: FormValues | null; edits: Edits }>({ values: null, edits: {} });
  const run = useContext(RunContext);
  // Morning form: is yesterday's close-out still empty? (Evenings closed in chat sometimes skip it, and that day's record is lost.)
  const [openClose, setOpenClose] = useState<{ date: string; missing: string[] } | null>(null);
  useEffect(() => {
    if (kind !== "bod" || !data?.date) return;
    const d = new Date(`${data.date}T12:00:00`);
    d.setDate(d.getDate() - 1);
    const y = `${d.getFullYear()}-${String(d.getMonth() + 1).padStart(2, "0")}-${String(d.getDate()).padStart(2, "0")}`;
    getRoutineForm("eod", y).then((r) => {
      if (!r.exists) return setOpenClose(null);
      const v = r.values;
      const missing = [
        !v.tasks.some((t) => t.done) && !v.extra.trim() ? "Done" : "",
        !v.watch_happened.trim() && !v.strive_happened.trim() ? "Forecast vs actual" : "",
        !v.day_in_brief.trim() && !v.pace && !v.depletion_state ? "Reflection" : "",
      ].filter(Boolean);
      setOpenClose(missing.length ? { date: y, missing } : null);
    }).catch(() => setOpenClose(null));
  }, [kind, data?.date]);

  const fetchForm = (d: string) => {
    setErr("");
    getRoutineForm(kind, d).then((r) => {
      setData(r);
      setEdits(load(SAVE_KEY(kind, r.date)));
      setAi({});
      asked.current = new Set();
    }).catch((e) => setErr(String(e instanceof Error ? e.message : e)));
  };
  useEffect(() => { setData(null); setDone([]); fetchForm(date); }, [kind, date]); // eslint-disable-line react-hooks/exhaustive-deps

  const v: FormValues | null = data ? { ...data.values, ...edits } : null;
  live.current = { values: v, edits };

  const set = <K extends keyof FormValues>(k: K, value: FormValues[K]) => {
    setDone([]);
    setEdits((e) => {
      const next = { ...e, [k]: value };
      if (data) try { localStorage.setItem(SAVE_KEY(kind, data.date), JSON.stringify(next)); } catch { /* private window */ }
      return next;
    });
  };

  async function draft(field: DraftField, replace: boolean) {
    const now = live.current.values;
    if (!data || !now) return;
    asked.current.add(field);
    const before = now[field];
    if (!replace && before.trim()) return;
    setAi((a) => ({ ...a, [field]: "busy" }));
    try {
      const text = await draftRoutineField(kind, data.date, field, now);
      // Never write over something typed while the model was working.
      if (text && live.current.values?.[field] === before) { set(field, text); setAi((a) => ({ ...a, [field]: "drafted" })); }
      else setAi((a) => ({ ...a, [field]: text ? undefined : "none" }));
    } catch (e) {
      setAi((a) => ({ ...a, [field]: undefined }));
      setErr(`Draft failed: ${e instanceof Error ? e.message : e}`);
    }
  }

  // Draft each marked field once, when there is enough to go on. Drafts run one after another so the model isn't flooded.
  const ready = !v ? [] : kind === "bod"
    ? [...(["gratitude"] as DraftField[]), ...(v.feeling.trim() && v.starting_state ? (["watch_for", "strive_for"] as DraftField[]) : [])]
    : v.watch_happened.trim() && v.strive_happened.trim() && v.depletion_state ? (["day_in_brief", "tomorrow_watch", "tomorrow_strive"] as DraftField[]) : [];
  const drafting = Object.values(ai).includes("busy");
  const next = ready.find((f) => v && !v[f].trim() && !asked.current.has(f) && !(f.startsWith("tomorrow") && !v.tomorrow.some((t) => t.trim())));
  useEffect(() => {
    if (!next || drafting) return;
    const t = setTimeout(() => void draft(next, false), 2500);
    return () => clearTimeout(t);
  }, [next, drafting, JSON.stringify(edits)]); // eslint-disable-line react-hooks/exhaustive-deps

  async function save() {
    if (!data) return;
    setBusy(true); setErr(""); setDone([]);
    try {
      // Read the note again first, so a box ticked or a line changed elsewhere since the form opened isn't put back.
      const fresh = (await getRoutineForm(kind, data.date)).values;
      const merged: FormValues = { ...fresh, ...edits };
      for (const list of ["savers", "tasks"] as const) {
        const mine = edits[list];
        if (!mine) continue;
        merged[list] = fresh[list].map((f) => {
          const same = (c: FormCheck) => c.text === f.text && c.section === f.section;
          const now = mine.find(same);
          const was = data.values[list].find(same);
          return now && (!was || now.done !== was.done || now.moved !== was.moved) ? { ...f, done: now.done, moved: now.moved } : f;
        });
      }
      const r = await saveRoutineForm(kind, data.date, merged);
      try { localStorage.removeItem(SAVE_KEY(kind, data.date)); } catch { /* private window */ }
      setDone(r);
      fetchForm(data.date);
    } catch (e) {
      setErr(String(e instanceof Error ? e.message : e));
    }
    setBusy(false);
  }

  const title = kind === "bod" ? "Start the day" : "Close the day";
  const head = (
    <div className="loki-page-head">
      <h2>{title}</h2>
      <div className="rf-head">
        <input type="date" value={data?.date ?? date} onChange={(e) => e.target.value && setDate(e.target.value)} aria-label="Date" />
        <button type="button" className="loki-chipbtn" onClick={() => navigate(`/routine/${kind === "bod" ? "eod" : "bod"}`)}>{kind === "bod" ? "Evening form" : "Morning form"}</button>
        <button type="button" className="loki-chipbtn" onClick={() => run(`/${kind}`)} title="Run the original routine as a conversation">Use chat instead</button>
      </div>
    </div>
  );
  if (!data || !v) return <div className="loki-page rf">{head}{err ? <p className="tk-err">{err}</p> : <p className="mx-meta">Reading your notes…</p>}</div>;

  const text = (k: keyof FormValues, label: string, opts: { rows?: number; hint?: string; draft?: DraftField; n?: number } = {}) => (
    <div className="rf-field">
      <label htmlFor={`rf-${k}`}>{opts.n ? <b>{opts.n}.</b> : null} {label}</label>
      {opts.hint && <small className="mx-meta">{opts.hint}</small>}
      <textarea id={`rf-${k}`} rows={Math.max(opts.rows ?? 2, Math.ceil((v[k] as string).length / 36))} className={opts.draft && ai[opts.draft] === "drafted" ? "rf-drafted" : ""} value={v[k] as string} onChange={(e) => { set(k, e.target.value as never); if (opts.draft) setAi((a) => ({ ...a, [opts.draft as DraftField]: undefined })); }} />
      {opts.draft && (
        <span className="rf-ai">
          <button type="button" className="loki-chipbtn" disabled={drafting} onClick={() => void draft(opts.draft as DraftField, true)}>{ai[opts.draft] === "busy" ? "Drafting…" : "✎ Suggest"}</button>
          {ai[opts.draft] === "drafted" && <small>AI draft. Edit it, clear it, or save to accept.</small>}
          {ai[opts.draft] === "none" && <small>Nothing to draft from.</small>}
        </span>
      )}
    </div>
  );
  const choice = (k: keyof FormValues, label: string, options: string[], n?: number) => (
    <div className="rf-field">
      <span className="rf-label">{n ? <b>{n}.</b> : null} {label}</span>
      <div className="rf-choice" role="group" aria-label={label}>
        {options.map((o) => <button type="button" key={o} className={`loki-chipbtn ${v[k] === o ? "tk-go" : ""}`} aria-pressed={v[k] === o} onClick={() => set(k, (v[k] === o ? "" : o) as never)}>{o}</button>)}
      </div>
    </div>
  );
  const num = (k: "weight_lbs" | "waist_in" | "sleep_h", label: string) => (
    <label className="rf-num">{label}<input type="text" inputMode="decimal" value={v[k]} onChange={(e) => set(k, e.target.value)} /></label>
  );
  const three = (k: "mits" | "tomorrow", label: string, n: number) => (
    <div className="rf-field">
      <span className="rf-label"><b>{n}.</b> {label}</span>
      {[0, 1, 2].map((i) => <input type="text" key={i} value={v[k][i] ?? ""} placeholder={`${i + 1}`} aria-label={`${label} ${i + 1}`} onChange={(e) => { const copy = [0, 1, 2].map((j) => v[k][j] ?? ""); copy[i] = e.target.value; set(k, copy); }} />)}
    </div>
  );
  const tick = (list: "savers" | "tasks", i: number, patch: Partial<FormCheck>) => set(list, v[list].map((c, j) => (j === i ? { ...c, ...patch } : c)));
  const block = (i: number, patch: Partial<FormBlock>) => set("focus", v.focus.map((b, j) => (j === i ? { ...b, ...patch } : b)));
  // Closing today while the evening is still going: what is left tonight, and the time the state answers are as of.
  const nowD = new Date();
  const closingToday = kind === "eod" && data?.date === localDate(nowD);
  const nowMin = nowD.getHours() * 60 + nowD.getMinutes();
  const tonight = closingToday ? (data?.today_events ?? []).filter((e) => { const t = startMinutes(e.time); return t !== null && t >= nowMin; }) : [];
  const asOf = closingToday ? ` (as of ${clock(nowD)})` : "";
  const plain = (s: string) => s.replace(/\s*\*\([^)]*\)\*/g, "").replace(/\[\[(?:[^\]|]*\|)?([^\]]*)\]\]/g, "$1").replace(/\*/g, "");

  return (
    <form className="loki-page rf" onSubmit={(e) => { e.preventDefault(); void save(); }}>
      {head}
      {!data.exists && <p className="mx-meta">There's no note for {data.date} yet. Saving creates it from your template.</p>}
      {openClose && (
        <p className="rf-openclose">
          Yesterday's close-out still has empty parts ({openClose.missing.join(", ")}).{" "}
          <button type="button" className="loki-chipbtn" onClick={() => navigate(`/routine/eod?date=${openClose.date}`)}>Fill in yesterday's evening form</button>
        </p>
      )}
      {kind === "bod" ? (
        <>
          <section className="mx-card">
            <div className="rf-field"><span className="rf-label"><b>1.</b> Weight, waist, sleep</span><div className="rf-nums">{num("weight_lbs", "Weight (lbs)")}{num("waist_in", "Waist (in)")}{num("sleep_h", "Sleep (h)")}</div></div>
            <div className="rf-field"><span className="rf-label"><b>2.</b> SAVERS completed</span><div className="rf-checks">{v.savers.map((c, i) => <label key={c.text}><input type="checkbox" checked={c.done} onChange={(e) => tick("savers", i, { done: e.target.checked })} /> {c.text}</label>)}</div></div>
            {choice("social_load", "Social load", ["Low", "Med", "High"], 3)}
            {choice("starting_state", "Starting state", ["Fresh", "Partial", "Depleted"], 4)}
          </section>
          <section className="mx-card">
            {data.yesterday.done.length > 0 && <p className="mx-meta">Yesterday: {data.yesterday.done.join(" · ")}{data.yesterday.carry ? ` · Carry: ${data.yesterday.carry}` : ""}</p>}
            {text("gratitude", "Gratitude", { n: 5, draft: "gratitude", hint: "Two or three lines; one is something you're challenged by." })}
            {text("feeling", "Feeling", { n: 6, rows: 1 })}
            {text("watch_for", "Watch for", { n: 7, draft: "watch_for" })}
            {text("strive_for", "Strive for", { n: 8, draft: "strive_for" })}
            {text("share_with", "Share with", { n: 9, rows: 1, hint: "Optional" })}
            {three("mits", "Today's 3", 10)}
          </section>
          <section className="mx-card">
            <h3>Focus windows</h3>
            {v.focus.map((b, i) => (
              <div className="rf-block" key={i}>
                <input type="text" value={b.time} placeholder="Time" aria-label="Time" onChange={(e) => block(i, { time: e.target.value })} />
                <input type="text" value={b.kind} placeholder="Type" aria-label="Type" onChange={(e) => block(i, { kind: e.target.value })} />
                <input type="text" value={b.what} placeholder="Assigned to" aria-label="Assigned to" onChange={(e) => block(i, { what: e.target.value })} />
                <button type="button" className="loki-chipbtn" aria-label="Remove block" onClick={() => set("focus", v.focus.filter((_, j) => j !== i))}>✕</button>
              </div>
            ))}
            <button type="button" className="loki-chipbtn" onClick={() => set("focus", [...v.focus, { time: "", kind: "", what: "" }])}>+ Add block</button>
            <div className="rf-field"><label htmlFor="rf-weather">Weather</label><input id="rf-weather" type="text" value={v.weather} onChange={(e) => set("weather", e.target.value)} /></div>
            {data.yesterday.moved_note && <p className="mx-meta">Yesterday's note on what moved (not added as a task): {data.yesterday.moved_note}</p>}
            {data.values.carried.length > 0 && (
              <div className="rf-field"><span className="rf-label">Carried from yesterday (added to today's tasks)</span>
                <div className="rf-checks rf-col">{data.values.carried.map((c) => <label key={c}><input type="checkbox" checked={v.carried.includes(c)} onChange={(e) => set("carried", e.target.checked ? [...v.carried, c] : v.carried.filter((x) => x !== c))} /> {plain(c)}</label>)}</div>
              </div>
            )}
          </section>
        </>
      ) : (
        <>
          {tonight.length > 0 && (
            <section className="mx-card">
              <h3>Still ahead tonight</h3>
              <ul className="rf-tonight">{tonight.map((e) => <li key={`${e.time}:${e.what}`}><b>{e.time}</b> {plain(e.what)}</li>)}</ul>
            </section>
          )}
          <section className="mx-card">
            <h3>Tasks</h3>
            {v.tasks.length === 0 && <p className="mx-meta">No tasks in this note.</p>}
            <div className="rf-tasks">
              {v.tasks.map((c, i) => c.section === data.routines_section ? null : (
                <div key={`${c.section}:${c.text}`}>
                  <label><input type="checkbox" checked={c.done} onChange={(e) => tick("tasks", i, { done: e.target.checked, moved: false })} /> {plain(c.text)} {c.text.includes("MIT") && <em>MIT</em>} <small className="mx-meta">{c.section}</small></label>
                  {!c.done && <button type="button" className={`loki-chipbtn ${c.moved ? "tk-go" : ""}`} aria-pressed={c.moved} onClick={() => tick("tasks", i, { moved: !c.moved })}>Carry to tomorrow</button>}
                </div>
              ))}
            </div>
            {text("notes", "Notes", { rows: 1, hint: "Optional" })}
          </section>
          <section className="mx-card">
            {text("watch_happened", "Watch for: what happened", { n: 1, hint: data.values.watch_for ? `This morning: ${data.values.watch_for}` : "No watch-for was set this morning." })}
            {text("strive_happened", "Strive for: what happened", { n: 2, hint: data.values.strive_for ? `This morning: ${data.values.strive_for}` : "No strive-for was set this morning." })}
            {choice("pace", `Pace${asOf}`, ["Natural", "Rushed", "Fragmented"], 3)}
            {choice("depletion_state", `Depletion state${asOf}`, ["Fresh", "Partial", "Depleted"])}
            {choice("masking_cost", `Masking cost${asOf}`, ["Low", "Med", "High"])}
            {text("masking_why", "What drove it", { rows: 1, hint: "Optional" })}
            {three("tomorrow", "Tomorrow's three", 4)}
            {text("extra", "Anything you did that wasn't on the list", { n: 5, rows: 1, hint: "Optional" })}
            {text("carry", "One thing to carry into tomorrow", { rows: 1, hint: "Optional" })}
          </section>
          <section className="mx-card">
            <h3>Drafts for your approval</h3>
            <p className="mx-meta">These fill in once you've answered 1 to 4. Edit or clear anything before saving.</p>
            {text("day_in_brief", "Day in brief", { draft: "day_in_brief" })}
            {text("tomorrow_watch", "Tomorrow's watch for", { draft: "tomorrow_watch" })}
            {text("tomorrow_strive", "Tomorrow's strive for", { draft: "tomorrow_strive" })}
            {data.tomorrow_events.length > 0 && <p className="mx-meta">Tomorrow: {data.tomorrow_events.map((e) => plain(e.what)).join(" · ")}</p>}
          </section>
        </>
      )}
      {err && <p className="tk-err" role="alert">{err}</p>}
      {done.length > 0 && (
        <section className="mx-card rf-done" role="status">
          <h3>Saved</h3>
          <ul>{done.map((d) => <li key={d}>{d}</li>)}</ul>
          <button type="button" className="loki-chipbtn" onClick={() => navigate("/b/today")}>Open Today</button>
        </section>
      )}
      <div className="bi-acts">
        <button type="submit" className="loki-chipbtn tk-go rf-save" disabled={busy || drafting}>{busy ? "Saving…" : drafting ? "Waiting for a draft…" : kind === "bod" ? "Save to today's note" : "Close the day"}</button>
        <small className="mx-meta">{kind === "bod" ? "Blank fields leave the note as it is." : "Also prepares tomorrow's note. Doesn't archive backlog items or edit the sprint note."}</small>
      </div>
    </form>
  );
}
