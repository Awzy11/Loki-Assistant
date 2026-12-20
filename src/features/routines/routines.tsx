import { createContext, useContext, useEffect, useState, type ReactNode } from "react";
import { navigate } from "../../router";
import { getRoutines, listCommands, runWorkflow, type RoutineDef, type SlashCommand } from "../../transport";

/** Routines that have a form: their buttons open it (the form can still start the conversation). */
export const FORMS: Record<string, string> = Object.fromEntries(
  Object.entries({ bod: "bod", eod: "eod", bow: "bow", eow: "eow", journal: "journal", "csc-schedule": "csc", "inbox-triage": "inbox", "backlog-triage": "backlog", bom: "bom", boq: "boq" }).map(([cmd, page]) => [`/${cmd}`, `/routine/${page}`]),
);

/** Starts a slash command (`/news`, …) in a fresh chat and sends it. Provided by App. */
export const RunContext = createContext<(command: string) => void>(() => {});

// The routines come from the profile (profile.toml → [[routines]]); fetched once and shared by every tab.
let cache: Promise<RoutineDef[]> | null = null;
export function useRoutines(): RoutineDef[] {
  const [list, setList] = useState<RoutineDef[]>([]);
  useEffect(() => {
    cache ??= getRoutines().catch(() => { cache = null; return []; });
    let alive = true;
    void cache.then((l) => alive && setList(l));
    return () => { alive = false; };
  }, []);
  return list;
}

/** Starting a routine: its form if it has one, a slash command in a new chat, or an n8n workflow started in the background. */
function useStart() {
  const run = useContext(RunContext);
  const [note, setNote] = useState<Record<string, string>>({});

  const start = (r: RoutineDef, arg = "") => {
    if (r.run === "workflow") {
      setNote((n) => ({ ...n, [r.id]: "Starting…" }));
      runWorkflow(r.id, false, arg).then(() => setNote((n) => ({ ...n, [r.id]: "Started. It runs in the background; check the note when it finishes." }))).catch((e) => setNote((n) => ({ ...n, [r.id]: String(e.message || e) })));
    } else if (FORMS[`/${r.id}`] && !arg) {
      navigate(FORMS[`/${r.id}`]);
    } else {
      run(`/${r.id}${arg ? ` ${arg}` : ""}`);
    }
  };
  return { start, note };
}

/** One routine's button. A routine that needs a link asks for it first. */
function RoutineButton({ r, note, start, children }: { r: RoutineDef; note?: string; start: (r: RoutineDef, arg?: string) => void; children: ReactNode }) {
  const [open, setOpen] = useState(false);
  const [url, setUrl] = useState("");
  const good = /^https?:\/\//i.test(url.trim());
  const go = () => { if (!good) return; start(r, url.trim()); setOpen(false); setUrl(""); };
  if (open) {
    return (
      <span className="rt-url">
        <input value={url} autoFocus aria-label={r.label} placeholder={r.ask || "Paste a link"} onChange={(e) => setUrl(e.target.value)} onKeyDown={(e) => e.key === "Enter" && go()} />
        <button type="button" className="loki-chipbtn" disabled={!good} onClick={go}>Run</button>
        <button type="button" className="loki-chipbtn" onClick={() => setOpen(false)}>Cancel</button>
      </span>
    );
  }
  return (
    <span className="rt-one">
      <button type="button" className="loki-chipbtn rt-btn" title={r.hint} disabled={note === "Starting…"} onClick={() => (r.input === "url" ? setOpen(true) : start(r))}>{children}</button>
      {note && <small className="db-dim"> {note}</small>}
    </span>
  );
}

/** How a routine runs, in a word. */
export const kindOfRoutine = (r: RoutineDef): "form" | "background" | "chat" => (r.run === "workflow" ? "background" : FORMS[`/${r.id}`] ? "form" : "chat");

/** Buttons that run the routines that belong on this tab. */
export default function RoutineBar({ tab }: { tab: string }) {
  const { start, note } = useStart();
  const list = useRoutines().filter((r) => r.tabs.includes(tab));
  if (!list.length) return null;
  return (
    <div className="rt-bar" role="group" aria-label="Run in Loki">
      <span className="rt-title">Run in Loki</span>
      {list.map((r) => (
        <RoutineButton key={r.id} r={r} note={note[r.id]} start={start}>▶ {r.label} <em>{r.run === "workflow" ? "workflow" : `/${r.id}`}</em></RoutineButton>
      ))}
    </div>
  );
}

/** Commands that act on the open chat; they aren't routines. */
const CHAT_CONTROLS = new Set(["clear", "context", "needsyou", "trust", "untrust", "trusted", "compact", "cloud", "exit"]);
const PERIODS: [string, string][] = [["daily", "Daily"], ["weekly", "Weekly"], ["monthly", "Monthly"], ["quarterly", "Quarterly"], ["anytime", "Anytime"]];

/** The routines that fit this moment (UI rule 8): before 1100 → BOD, after → EOD, Monday → BOW, weekend → EOW,
 *  first days of a month or quarter → BOM / BOQ. A suggestion only; every routine stays in its group below. */
export function routinesForNow(d = new Date()): string[] {
  const h = d.getHours(), wd = d.getDay(), md = d.getDate(), m = d.getMonth();
  const out: string[] = [];
  if (md <= 7 && m % 3 === 0) out.push("boq");
  else if (md <= 7) out.push("bom");
  if (wd === 1 && h < 14) out.push("bow");
  if (wd === 0 || wd === 6) out.push("eow");
  out.push(h < 11 ? "bod" : "eod");
  return out;
}

/** Every routine on one page, grouped by how often it comes round, then the other slash commands. */
export function RoutinesPage() {
  const { start, note } = useStart();
  const run = useContext(RunContext);
  const list = useRoutines();
  const [commands, setCommands] = useState<SlashCommand[]>([]);
  useEffect(() => {
    let alive = true;
    void listCommands().then((c) => alive && setCommands(c)).catch(() => {});
    return () => { alive = false; };
  }, []);
  const listed = new Set(list.map((r) => r.id));
  const others = list.length ? commands.filter((c) => !listed.has(c.name) && !CHAT_CONTROLS.has(c.name)) : [];
  const groups = [...PERIODS, ...[...new Set(list.map((r) => r.period))].filter((p) => !PERIODS.some(([k]) => k === p)).map((p): [string, string] => [p, p || "Other"])];
  return (
    <div className="loki-page rf">
      <div className="loki-page-head"><h2>Routines</h2></div>
      {!list.length && <p className="mx-meta">Loading…</p>}
      {(() => {
        const now = routinesForNow().map((id) => list.find((r) => r.id === id)).filter((r): r is NonNullable<typeof r> => !!r);
        return now.length > 0 && (
          <section className="mx-card rt-now">
            <h3>Right now</h3>
            {now.map((r) => (
              <div key={r.id} className="rt-row">
                <div><b>{r.label}</b><small className="mx-meta">{r.hint}</small></div>
                <RoutineButton r={r} note={note[r.id]} start={start}>{kindOfRoutine(r) === "form" ? "Open" : "Run"} ▸</RoutineButton>
              </div>
            ))}
          </section>
        );
      })()}
      {groups.map(([period, title]) => {
        const here = list.filter((r) => r.period === period);
        if (!here.length) return null;
        return (
          <section key={period} className="mx-card">
            <h3>{title}</h3>
            {here.map((r) => (
              <div key={r.id} className="rt-row">
                <div><b>{r.label}</b> <span className={`rt-kind rt-${kindOfRoutine(r)}`}>{kindOfRoutine(r)}</span><small className="mx-meta">{r.hint}</small></div>
                <RoutineButton r={r} note={note[r.id]} start={start}>{kindOfRoutine(r) === "form" ? "Open" : "Run"} ▸</RoutineButton>
              </div>
            ))}
          </section>
        );
      })}
      {others.length > 0 && (
        <details className="mx-card">
          <summary>Other chat commands ({others.length})</summary>
          {others.map((c) => (
            <div key={c.name} className="rt-row">
              <div><b>/{c.name}</b><small className="mx-meta">{c.description}</small></div>
              <button type="button" className="loki-chipbtn rt-btn" onClick={() => run(`/${c.name}`)}>Run ▸</button>
            </div>
          ))}
        </details>
      )}
    </div>
  );
}
