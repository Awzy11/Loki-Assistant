import PrBoard from "./PrBoard";
import { useCallback, useEffect, useMemo, useState } from "react";
import { navigate } from "../../router";
import { fitnessNote, fitnessOverview, fitnessSave, getNeedsYou, type FitnessOverview } from "../../transport";
import { addPrRow, fmGet, fmSet, parse, plainMd, prLifts, serialize, type Part } from "./fitnessNote";

/** `/fitness` — the week's sessions on the lean page; each session, the program, methodology, PRs and flags one tap
 *  away (`/fitness/s:<path>`, `/fitness/program`, …). The week comes from the training notes dated in it, since BOW,
 *  EOW and in-stride moves change those; the program's week layout is shown beside it as the plan. */

const WD = ["Mon", "Tue", "Wed", "Thu", "Fri", "Sat", "Sun"];
const md = (d: string) => `${+d.slice(5, 7)}/${+d.slice(8, 10)}`;
const shift = (d: string, n: number) => {
  const x = new Date(`${d}T12:00:00`);
  x.setDate(x.getDate() + n);
  return x.toISOString().slice(0, 10);
};

/** The program note's week-layout session names and this week's progression row, read from its tables. */
function programWeek(content: string, monday: string) {
  const { parts } = parse(content);
  const tables = parts.filter((p) => p.kind === "table") as Extract<Part, { kind: "table" }>[];
  const layout = tables.find((t) => /^session$/i.test(t.header[0] ?? ""));
  const prog = tables.find((t) => /^week$/i.test(t.header[0] ?? "") && t.header.some((h) => /dates?/i.test(h)));
  const sessions = (layout?.rows ?? []).map((r) => ({ name: plainMd(r[0]?.text ?? ""), what: plainMd(r[1]?.text ?? ""), time: r[2]?.text ?? "" }));
  const di = prog?.header.findIndex((h) => /dates?/i.test(h)) ?? -1;
  const row = prog?.rows.find((r) => (r[di]?.text ?? "").startsWith(md(monday)));
  const focus = row ? Object.fromEntries(prog!.header.map((h, i) => [h, plainMd(row[i]?.text ?? "")])) : null;
  const title = parts.find((p) => p.kind === "text" && p.style === "h1") as Extract<Part, { kind: "text" }> | undefined;
  return { sessions, focus, title: title?.text ?? "" };
}

/** Does a training note's title belong to a program session ("Strength A — Hinge + Push" ↔ "Strength A")? */
const KEYS: [RegExp, RegExp][] = [
  [/strength a/i, /strength a|hinge/i],
  [/strength b/i, /strength b|squat/i],
  [/condition|metcon|mixed/i, /condition|metcon|station|emom|amrap|mixed/i],
  [/zone ?2/i, /zone ?2|aerobic|easy|steady/i],
];
const matches = (session: string, noteTitle: string) => {
  const k = KEYS.find(([s]) => s.test(session));
  return k ? k[1].test(noteTitle) : noteTitle.toLowerCase().includes(session.split(/[—-]/)[0].trim().toLowerCase());
};

export default function FitnessPage({ view, onAsk }: { view?: string; onAsk: (prompt: string) => void }) {
  if (view?.startsWith("s:")) return <NoteView path={view.slice(2)} kind="session" />;
  if (view === "prs") return <PrBoard />;
  if (view === "prs-edit") return <NoteView path="80 - Reference/Health/Personal Records.md" kind="list" />;
  if (view === "flags") return <NoteView path="80 - Reference/Health/Training Flags.md" kind="list" />;
  if (view?.startsWith("read:")) return <NoteView path={view.slice(5)} kind="read" />;
  return <Week onAsk={onAsk} />;
}

function Week({ onAsk }: { onAsk: (prompt: string) => void }) {
  const [week, setWeek] = useState<string | undefined>(undefined);
  const [ov, setOv] = useState<FitnessOverview | null>(null);
  const [prog, setProg] = useState<ReturnType<typeof programWeek> | null>(null);
  const [err, setErr] = useState("");
  useEffect(() => {
    setErr("");
    fitnessOverview(week)
      .then(async (o) => {
        setOv(o);
        if (o.program) setProg(programWeek((await fitnessNote(o.program.path)).content, o.monday));
        else setProg(null);
      })
      .catch((e) => setErr(String(e)));
  }, [week]);

  const [energy, setEnergy] = useState("");
  useEffect(() => { getNeedsYou().then((n) => setEnergy(n.state.starting_state ? `Starting state today: ${n.state.starting_state}.` : "No starting state logged today.")).catch(() => {}); }, []);
  const unplaced = useMemo(() => (prog?.sessions ?? []).filter((s) => !(ov?.notes ?? []).some((n) => matches(s.name, n.title))), [prog, ov]);
  if (!ov) return <div className="loki-page fit"><p className="loki-home-note">{err || "Loading the week…"}</p></div>;
  const done = ov.notes.filter((n) => n.logged).length;
  const focus = prog?.focus;
  const focusLine = focus ? Object.entries(focus).filter(([h]) => !/^(week|dates?)$/i.test(h)).map(([h, v]) => `${h}: ${v}`) : [];

  return (
    <div className="loki-page fit">
      <div className="fit-head">
        <button type="button" className="fit-nav" aria-label="Previous week" onClick={() => setWeek(shift(ov.monday, -7))}>‹</button>
        <div>
          <h2>Week of {md(ov.monday)}{focus ? ` · Week ${focus.Week ?? ""}` : ""}{focus?.Focus ? ` · ${focus.Focus}` : ""}</h2>
          <p className="loki-home-note">{prog?.title || "No program note found"} · {done} of {ov.notes.length} logged</p>
        </div>
        <button type="button" className="fit-nav" aria-label="Next week" onClick={() => setWeek(shift(ov.monday, 7))}>›</button>
      </div>

      {(() => {
        const open = ov.notes.filter((n) => !n.logged).sort((a, b) => a.date.localeCompare(b.date));
        const next = open.find((n) => n.date >= ov.today) ?? open[open.length - 1];
        return (
          <section className="now-card fit-next">
            <h3>Next up</h3>
            {next ? (
              <button type="button" className="fit-sess" onClick={() => navigate(`/fitness/s:${next.path}`)}>
                <b>{next.title}</b><span>{next.date === ov.today ? "Today · fill in" : `${WD[(new Date(next.date + "T12:00").getDay() + 6) % 7]} ${md(next.date)}${next.date < ov.today ? " · not filled in yet" : ""}`}</span>
              </button>
            ) : <p className="loki-home-note">{ov.notes.length ? "Everything placed this week is logged." : "Nothing placed this week yet."}</p>}
            {energy && <p className="fit-energy">{energy} <button type="button" className="loki-chipbtn" onClick={() => navigate("/b/rhythm")}>Energy and sleep</button></p>}
          </section>
        );
      })()}

      <section className="fit-days">
        {WD.map((w, i) => {
          const d = shift(ov.monday, i);
          const ns = ov.notes.filter((n) => n.date === d);
          return (
            <div key={d} className={`fit-day ${d === ov.today ? "today" : ""}`}>
              <span className="fit-dn">{w} <em>{md(d)}</em></span>
              {ns.length ? ns.map((n) => (
                <button type="button" key={n.path} className={`fit-sess ${n.logged ? "logged" : ""}`} onClick={() => navigate(`/fitness/s:${n.path}`)}>
                  <b>{n.title}</b><span>{n.logged ? "✓ Logged" : "Fill in"}</span>
                </button>
              )) : <span className="fit-rest">—</span>}
            </div>
          );
        })}
      </section>

      {unplaced.length > 0 && (
        <section className="now-card">
          <h3>From the program, not placed this week yet</h3>
          <ul className="fit-unplaced">
            {unplaced.map((s) => (
              <li key={s.name}>
                <span><b>{s.name}</b> <em>{s.time}</em></span>
                <button type="button" className="loki-chipbtn" onClick={() => onAsk(`Prep the "${s.name}" training note for this week (${md(ov.monday)} week). Ask me which day it goes on, then create it in 15 - Training/ from the right template, using the program note, this week's progression row, and Training Flags.`)}>Ask Loki to prep it</button>
              </li>
            ))}
          </ul>
        </section>
      )}

      {focusLine.length > 0 && <p className="fit-focus">{focusLine.join(" · ")}</p>}

      <nav className="now-chips" aria-label="Fitness reference">
        {ov.program && <button type="button" className="now-chip" onClick={() => navigate(`/fitness/read:${ov.program!.path}`)}>Program</button>}
        <button type="button" className="now-chip" onClick={() => navigate(`/fitness/read:${ov.refs.method}`)}>Methodology</button>
        <button type="button" className="now-chip" onClick={() => navigate("/fitness/prs")}>PRs</button>
        <button type="button" className="now-chip" onClick={() => navigate("/fitness/flags")}>Flags</button>
      </nav>
    </div>
  );
}

/** A note as a form: tables become rows of inputs, `**Label:**` lines become fields, and the rest reads as text.
 *  `session` = a training note; `list` = PRs / Flags (every column editable, rows can be added); `read` = view only. */
const PRS_PATH = "80 - Reference/Health/Personal Records.md";

/** "Log a PR": adds a dated row to Personal Records, linked to this session, above that lift's older rows. */
function PrLogger({ session }: { session: string }) {
  const [open, setOpen] = useState(false);
  const [lifts, setLifts] = useState<string[]>([]);
  const [f, setF] = useState({ lift: "", best: "", notes: "" });
  const [msg, setMsg] = useState("");
  const date = session.match(/\d{4}-\d{2}-\d{2}/)?.[0] ?? new Date().toISOString().slice(0, 10);
  useEffect(() => { if (open) fitnessNote(PRS_PATH).then((n) => setLifts(prLifts(n.content))).catch(() => {}); }, [open]);
  const add = async () => {
    try {
      const n = await fitnessNote(PRS_PATH);
      await fitnessSave(PRS_PATH, addPrRow(n.content, [f.lift, f.best, date, `[[${session}]]`, f.notes]), n.exists ? n.content : "");
      setMsg(`Logged: ${f.lift} ${f.best}`);
      setF({ lift: "", best: "", notes: "" });
      setOpen(false);
    } catch (e) { setMsg(String(e).replace(/^Error: /, "")); }
  };
  if (!open) return <span className="fit-pr"><button type="button" className="loki-chipbtn" onClick={() => setOpen(true)}>★ Log a PR</button>{msg && <span className="fit-pr-msg">{msg}</span>}</span>;
  return (
    <div className="fit-pr-form">
      <input list="fit-pr-lifts" placeholder="Lift or event" value={f.lift} onChange={(e) => setF({ ...f, lift: e.target.value })} />
      <datalist id="fit-pr-lifts">{lifts.map((l) => <option key={l} value={l} />)}</datalist>
      <input placeholder="Best (e.g. 275 lb × 5, 18:56)" value={f.best} onChange={(e) => setF({ ...f, best: e.target.value })} />
      <input placeholder="Notes (optional)" value={f.notes} onChange={(e) => setF({ ...f, notes: e.target.value })} />
      <button type="button" className="now-btn primary" disabled={!f.lift.trim() || !f.best.trim()} onClick={() => void add()}>Add to PRs</button>
      <button type="button" className="loki-chipbtn" onClick={() => setOpen(false)}>Cancel</button>
    </div>
  );
}

function NoteView({ path, kind }: { path: string; kind: "session" | "list" | "read" }) {
  const [base, setBase] = useState<string | null>(null);
  const [exists, setExists] = useState(true);
  const [parts, setParts] = useState<Part[]>([]);
  const [lines, setLines] = useState<string[]>([]);
  const [dirty, setDirty] = useState(false);
  const name = path.split("/").pop()!.replace(/\.md$/, "");
  const [msg, setMsg] = useState("");
  const [totals, setTotals] = useState({ duration_min: "", session_rpe: "" });
  const load = useCallback(() => {
    fitnessNote(path)
      .then((n) => {
        const p = parse(n.content);
        if (kind === "list") p.parts.forEach((x) => x.kind === "table" && x.rows.forEach((r) => r.forEach((c) => (c.edit = true))));
        setBase(n.content);
        setTotals({ duration_min: fmGet(n.content, "duration_min"), session_rpe: fmGet(n.content, "session_rpe") });
        setExists(n.exists);
        setLines(p.lines);
        setParts(p.parts);
        setDirty(false);
      })
      .catch((e) => setMsg(String(e)));
  }, [path, kind]);
  useEffect(load, [load]);

  const edit = (fn: (ps: Part[]) => void) => {
    setParts((ps) => {
      const next = structuredClone(ps);
      fn(next);
      return next;
    });
    setDirty(true);
    setMsg("");
  };
  const save = async () => {
    if (base === null) return;
    let content = serialize(lines, parts);
    // rows added to a list table go right after its last row
    for (const t of [...parts].reverse()) {
      if (t.kind !== "table") continue;
      const orig = parse(base).parts.find((x) => x.kind === "table" && x.start === t.start) as typeof t | undefined;
      const extra = t.rows.slice(orig?.rows.length ?? t.rows.length).filter((r) => r.some((c) => c.text.trim()));
      if (!extra.length) continue;
      const ls = content.split("\n");
      const at = t.start + 2 + (orig?.rows.length ?? 0);
      ls.splice(at, 0, ...extra.map((r) => `| ${r.map((c) => c.text.replace(/\|/g, "/")).join(" | ")} |`));
      content = ls.join("\n");
    }
    if (kind === "session") content = fmSet(content, totals);
    try {
      await fitnessSave(path, content, exists ? base : "");
      setMsg("Saved to the note.");
      load();
    } catch (e) {
      setMsg(String(e).replace(/^Error: /, ""));
    }
  };

  const ro = kind === "read";
  return (
    <div className="loki-page fit fit-note">
      <div className="fit-bar">
        <button type="button" className="loki-chipbtn" onClick={() => navigate(path === PRS_PATH ? "/fitness/prs" : "/fitness")}>{path === PRS_PATH ? "‹ Records" : "‹ Week"}</button>
        <b className="fit-name">{name}</b>
        {!ro && <button type="button" className="now-btn primary" disabled={!dirty} onClick={() => void save()}>{dirty ? "Save" : "Saved"}</button>}
      </div>
      {msg && <p className="loki-home-note" role="status">{msg}</p>}
      {base === null && !msg && <p className="loki-home-note">Opening…</p>}
      {kind === "session" && base !== null && (
        <div className="fit-totals">
          <label>Duration <input inputMode="numeric" placeholder="min" value={totals.duration_min}
            onChange={(e) => { setTotals((t) => ({ ...t, duration_min: e.target.value.replace(/[^0-9]/g, "") })); setDirty(true); }} /> min</label>
          <label>Session RPE
            <span className="loki-form-pills">
              {["5", "6", "7", "8", "9", "10"].map((n) => (
                <button key={n} type="button" className={totals.session_rpe === n ? "on" : ""}
                  onClick={() => { setTotals((t) => ({ ...t, session_rpe: t.session_rpe === n ? "" : n })); setDirty(true); }}>{n}</button>
              ))}
            </span>
          </label>
          <PrLogger session={name} />
        </div>
      )}
      {(() => {
        const firstH2 = parts.findIndex((x) => x.kind === "text" && x.style === "h2");
        const intro = parts.slice(0, firstH2 < 0 ? 0 : firstH2).filter((x) => x.kind === "text" && x.style !== "h1") as Extract<Part, { kind: "text" }>[];
        return intro.length > 0 && kind === "session" ? (
          <details className="mx-details fit-intro"><summary>Plan notes</summary>{intro.map((x) => <p key={x.line} className="fit-t fit-em">{plainMd(x.text.replace(/^\*|\*$/g, ""))}</p>)}</details>
        ) : null;
      })()}
      {parts.map((p, pi) => {
        if (p.kind === "text") {
          if (p.style === "h1") return null;
          if (kind === "session" && !parts.slice(0, pi).some((x) => x.kind === "text" && x.style === "h2")) return null;
          const T = p.style === "h2" ? "h3" : p.style === "h3" ? "h4" : "p";
          return <T key={pi} className={`fit-t fit-${p.style}`}>{plainMd(p.text)}</T>;
        }
        if (p.kind === "field") {
          return (
            <div key={pi} className="fit-field">
              <label>{p.label}</label>
              {p.bullets ? (
                <textarea rows={Math.max(2, p.bullets.items.length)} readOnly={ro} value={p.bullets.items.join("\n")} onChange={(e) => edit((ps) => { (ps[pi] as typeof p).bullets!.items = e.target.value.split("\n"); })} />
              ) : (
                <input readOnly={ro} value={p.value.replace(/^\*\(.*\)\*$/, "")} placeholder={/^\*\(.*\)\*$/.test(p.value) ? p.value.slice(2, -2) : ""} onChange={(e) => edit((ps) => { (ps[pi] as typeof p).value = e.target.value; })} />
              )}
            </div>
          );
        }
        return (
          <div key={pi} className="fit-table-wrap">
            <table className="fit-table">
              <thead><tr>{p.header.map((h, i) => <th key={i}>{plainMd(h)}</th>)}</tr></thead>
              <tbody>
                {p.rows.map((r, ri) => (
                  <tr key={ri}>
                    {r.map((c, ci) => (
                      <td key={ci}>
                        {c.edit && !ro ? (
                          <input aria-label={`${p.header[ci]} ${r[0]?.text ?? ""}`} value={c.text} inputMode={/weight|reps|load|rpe|time|dist/i.test(p.header[ci] ?? "") ? "decimal" : undefined}
                            onChange={(e) => edit((ps) => { ((ps[pi] as typeof p).rows[ri][ci]).text = e.target.value; })} />
                        ) : <span>{plainMd(c.text)}</span>}
                      </td>
                    ))}
                  </tr>
                ))}
              </tbody>
            </table>
            {kind === "list" && (
              <button type="button" className="loki-chipbtn" onClick={() => edit((ps) => { const t = ps[pi] as typeof p; t.rows.push(t.header.map(() => ({ text: "", edit: true }))); })}>+ Add a row</button>
            )}
          </div>
        );
      })}
      {!exists && kind === "list" && <p className="loki-home-note">This note doesn't exist yet. Saving creates it in the vault.</p>}
    </div>
  );
}
