import { useEffect, useState } from "react";
import { navigate } from "../router";
import { answerTask, cancelSchedule, getSchedules, getTasks, startTask, stopTask, type ScheduleInfo, type TaskInfo, type TasksView, type NeedsYou } from "../transport";
import { briefingOf } from "./spaces";

type Tab = "needs" | "working" | "done";
type BItem = { name: string; area: string; sprint?: string; status?: string; next_action?: string; link?: string | null };

const hhmm = (secs?: number) => (secs && secs > 0 ? new Date(secs * 1000).toLocaleTimeString([], { hour: "2-digit", minute: "2-digit" }) : "");

/** Every task (Loki's and the vault's), read on open, after each change, and every 30 s while the panel is shown. */
export function useTasks(trigger: unknown): [TasksView | null, () => void] {
  const [view, setView] = useState<TasksView | null>(null);
  const load = () => { getTasks().then(setView).catch(() => {}); };
  useEffect(() => {
    load();
    const t = window.setInterval(load, 30_000);
    return () => window.clearInterval(t);
  }, [trigger]);
  return [view, load];
}

/** Reminders, routines and watches set by asking, folded under Working (UI rule 2). Cancelling one is a tap. */
function Scheduled({ trigger }: { trigger: unknown }) {
  const [list, setList] = useState<ScheduleInfo[]>([]);
  const load = () => { getSchedules().then(setList).catch(() => {}); };
  useEffect(load, [trigger]);
  if (list.length === 0) return null;
  const when = (secs: number) => new Date(secs * 1000).toLocaleString([], { weekday: "short", hour: "2-digit", minute: "2-digit" });
  return (
    <details className="tp-sched">
      <summary>Scheduled · {list.length}</summary>
      {list.map((s) => (
        <article key={s.id} className="tp-card">
          <div className="tp-task-h"><div className="tp-title">{s.title}</div><span className="tp-state">{s.kind}</span></div>
          <div className="tp-meta">{s.when} · next {when(s.next)}</div>
          <div className="tp-acts"><button type="button" className="loki-chipbtn" onClick={() => void cancelSchedule(s.id).then(load)}>Cancel</button></div>
        </article>
      ))}
    </details>
  );
}

/** A live Loki run, as the Tasks panel and the chat's thread card show it. */
export type LiveRun = { title: string; status: string; elapsedSec: number; steps: number; onOpen: () => void } | null;

/** How far along a run looks: grows with time and with each step, never reaches the end until the run does.
 *  A plain bar that moves only when something happens (UI rule 11: no looping animation). */
export const runProgress = (elapsedSec: number, steps: number) => Math.min(0.95, 1 - Math.exp(-(elapsedSec / 90 + steps / 8)));

export function ProgressBar({ value, label }: { value: number; label: string }) {
  return (
    <div className="pb" role="progressbar" aria-label={label} aria-valuemin={0} aria-valuemax={100} aria-valuenow={Math.round(value * 100)}>
      <div className="pb-fill" style={{ width: `${Math.round(value * 100)}%` }} />
    </div>
  );
}

/** Where an output opens: the server gives each one a link (a vault note opens in Obsidian). */
const outputHref = (o: TaskInfo["outputs"][number]): string | null => o.href || null;

/** One task: its state, summary, steps (finished ones with what they found), outputs, and tap answers when it's Ready for you. */
export function TaskCard({ t, busy, onAnswer, onStop, onAsk, onHand }: { t: TaskInfo; busy: boolean; onAnswer: (t: TaskInfo, choice: string) => void; onStop?: (t: TaskInfo) => void; onAsk?: (p: string) => void; onHand?: (t: TaskInfo) => void }) {
  const [open, setOpen] = useState(false);
  const conv = t.thread || t.session_id;
  const doneSteps = t.steps.filter((s) => s.done).length;
  return (
    <article className={`tp-card tp-task tp-${t.status}`}>
      <div className="tp-task-h">
        {conv ? <button type="button" className="tp-title tp-link" onClick={() => navigate(`/chat/${encodeURIComponent(conv)}`)}>{t.title}</button> : <div className="tp-title">{t.title}</div>}
        <span className="tp-state">{t.state}</span>
      </div>
      {t.summary && <div className="tp-sub">{t.summary}</div>}
      {t.question && <div className="tp-q">{t.question}</div>}
      {t.steps.length > 0 && (
        <button type="button" className="tp-steps-toggle" aria-expanded={open} onClick={() => setOpen(!open)}>
          {doneSteps} of {t.steps.length} steps{open ? " ▴" : " ▾"}
        </button>
      )}
      {open && (
        <ol className="tp-steps">
          {t.steps.map((s, i) => (
            <li key={i} className={s.done ? "done" : ""}>
              <span className="tp-step-mark">{s.done ? "✓" : "·"}</span> {s.text}
              {s.finding && <div className="tp-finding">{s.finding}</div>}
            </li>
          ))}
        </ol>
      )}
      {t.outputs.length > 0 && (
        <div className="tp-outputs">
          {t.outputs.map((o, i) => {
            const href = outputHref(o);
            return href ? <a key={i} className="tp-out" href={href} target={href.startsWith("http") ? "_blank" : undefined} rel="noreferrer" onClick={(e) => { if (href.startsWith("/")) { e.preventDefault(); navigate(href); } }}>{o.label || o.target}</a> : <span key={i} className="tp-out">{o.label || o.target}</span>;
          })}
        </div>
      )}
      {t.meta && <div className="tp-meta">{t.meta}</div>}
      {!t.meta && t.source === "task" && <div className="tp-meta">{t.role ? `${t.role} · ` : ""}{t.status === "done" || t.status === "stopped" ? `finished ${hhmm(t.updated)}` : `started ${hhmm(t.created)}`}</div>}
      {(t.choices.length > 0 || onStop || onAsk || onHand) && (
        <div className="tp-acts">
          {t.choices.map((c) => <button key={c} type="button" className="loki-chipbtn" disabled={busy} onClick={() => onAnswer(t, c)}>{c}</button>)}
          {onAsk && <button type="button" className="loki-chipbtn" onClick={() => onAsk(`Help me with "${t.title}".${t.summary ? ` Next action: ${t.summary}.` : ""}`)}>Ask Loki</button>}
          {onHand && <button type="button" className="loki-chipbtn" disabled={busy} title="Loki works on it in the background and reports back" onClick={() => onHand(t)}>Hand to Loki</button>}
          {onStop && <button type="button" className="loki-chipbtn" disabled={busy} onClick={() => onStop(t)}>Stop</button>}
        </div>
      )}
    </article>
  );
}

/** Layout A's right panel: Needs you (tasks Ready for you, the vault's and Loki's) / Working / Done, all from the server. */
export default function TasksPanel({ data, refresh, onAsk, run, full }: { data: NeedsYou | null; refresh: () => void; onAsk: (p: string) => void; run: LiveRun; full?: boolean }) {
  const [tab, setTab] = useState<Tab>(() => (localStorage.getItem("loki.tasks.tab") as Tab) || "needs");
  const pick = (t: Tab) => { setTab(t); localStorage.setItem("loki.tasks.tab", t); };
  const [view, reload] = useTasks(data);
  const [busy, setBusy] = useState<string | null>(null);

  const all = view?.tasks ?? [];
  const ready = all.filter((t) => t.status === "needs_you");
  const working = all.filter((t) => t.status === "queued" || t.status === "working");
  const finished = view?.finished ?? [];
  // Needs-you items marked done today (Loki's own finished tasks are in `finished`).
  const doneItems = (view?.done ?? []).filter((d) => d.kind === "needs_you");
  const active = ((briefingOf(data, "backlog")?.data as { items?: BItem[] } | undefined)?.items ?? []).filter((i) => i.sprint === "active");

  async function act(t: TaskInfo, f: () => Promise<void>) {
    setBusy(t.id);
    try {
      await f();
      if (t.source === "needs_you") refresh();
      reload();
    } finally {
      setBusy(null);
    }
  }

  const counts: Record<Tab, number> = { needs: ready.length, working: working.length + active.length + (run ? 1 : 0), done: finished.length + doneItems.length };
  const tabBtn = (t: Tab, label: string) => (
    <button type="button" role="tab" aria-selected={tab === t} className={`tp-tab${tab === t ? " on" : ""}`} onClick={() => pick(t)}>
      {label}{counts[t] > 0 && <span className="tp-n">{counts[t]}</span>}
    </button>
  );
  return (
    <aside className={`tp${full ? " tp-full" : ""}`} aria-label="Tasks">
      <div className="tp-h">Tasks</div>
      <div className="tp-tabs" role="tablist">{tabBtn("needs", "Needs you")}{tabBtn("working", "Working")}{tabBtn("done", "Done")}</div>
      <div className="tp-body">
        {!view && !data && <div className="tp-empty">Loading…</div>}
        {tab === "needs" && (ready.length === 0 ? (view || data) && <div className="tp-empty">Nothing needs you right now.</div> : ready.map((t) => (
          <TaskCard key={t.id} t={t} busy={busy === t.id} onAnswer={(x, c) => void act(x, () => answerTask(x, c))} onAsk={t.source === "needs_you" ? onAsk : undefined}
            onHand={t.source === "needs_you" ? (x) => void act(x, async () => { await startTask(x.title, `Work on this item from my list: "${x.title}".${x.summary ? ` Next action: ${x.summary}.` : ""}${x.source_path ? ` It comes from the note ${x.source_path}.` : ""} Do what you can with your tools, and say what's left for me.`); pick("working"); }) : undefined}
            onStop={t.source === "task" && t.kind !== "suggestion" && t.kind !== "checkin" ? (x) => void act(x, () => stopTask(x.id)) : undefined} />
        )))}
        {tab === "working" && (
          <>
            {run && (
              <article className="tp-card tp-run">
                <button type="button" className="tp-title tp-link" onClick={run.onOpen}>{run.title}</button>
                <div className="tp-sub">{run.status}</div>
                <ProgressBar value={runProgress(run.elapsedSec, run.steps)} label="Loki's progress" />
                <div className="tp-meta">{run.elapsedSec}s · {run.steps} step{run.steps === 1 ? "" : "s"}</div>
              </article>
            )}
            {working.map((t) => <TaskCard key={t.id} t={t} busy={busy === t.id} onAnswer={(x, c) => void act(x, () => answerTask(x, c))} onStop={(x) => void act(x, () => stopTask(x.id))} />)}
            {active.map((i) => (
              <article key={`${i.area}/${i.name}`} className="tp-card">
                <div className="tp-title">{i.name}</div>
                {i.next_action && <div className="tp-sub">{i.next_action}</div>}
                <div className="tp-meta">{i.area}{i.status ? ` · ${i.status}` : ""} · this sprint</div>
              </article>
            ))}
            {!run && active.length === 0 && working.length === 0 && <div className="tp-empty">Nothing in progress. Loki's tasks and active sprint items show here.</div>}
            <Scheduled trigger={view} />
            <button type="button" className="tp-more" onClick={() => navigate("/b/backlog")}>Open the backlog</button>
          </>
        )}
        {tab === "done" && (finished.length + doneItems.length === 0 ? <div className="tp-empty">Items you mark done today, and Loki's finished tasks, show here.</div> : (
          <>
            {finished.map((t) => <TaskCard key={t.id} t={t} busy={false} onAnswer={() => {}} />)}
            {doneItems.map((d) => (
              <article key={`n/${d.id}`} className="tp-card tp-done">
                <div className="tp-title">{d.title}</div>
                <div className="tp-meta">{hhmm(d.at)}</div>
              </article>
            ))}
          </>
        ))}
      </div>
    </aside>
  );
}

/** Longer work inside the chat timeline: one card with what Loki is doing, a progress bar and a way to stop. */
export function ThreadCard({ status, elapsedSec, steps, remote, onStop, children }: { status: string; elapsedSec: number; steps: number; remote: boolean; onStop?: () => void; children?: React.ReactNode }) {
  return (
    <div className="tc" aria-live="polite">
      <div className="tc-h">
        <span className="tc-tag">Working</span>
        <span className="tc-status">{status || (remote ? "on another device" : "thinking")}</span>
        <span className="tc-time">{elapsedSec}s</span>
        {onStop && <button type="button" className="loki-stop loki-stop-inline" onClick={onStop} title="Stop this reply">■ Stop</button>}
      </div>
      <ProgressBar value={runProgress(elapsedSec, steps)} label="Loki's progress" />
      {children && <div className="tc-body">{children}</div>}
    </div>
  );
}
