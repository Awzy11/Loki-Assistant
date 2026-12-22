import { useEffect, useState } from "react";
import { navigate } from "../router";
import { decideNeedsYou, getJobs, type JobInfo, type JobsView, type NeedsItem, type NeedsYou } from "../transport";
import { briefingOf } from "./spaces";

type Tab = "needs" | "working" | "done";
type BItem = { name: string; area: string; sprint?: string; status?: string; next_action?: string; link?: string | null };

/** Plain words for a job's state (UI rule 6: no alarm wording for ordinary state). */
const jobState: Record<JobInfo["status"], string> = { queued: "Waiting its turn", working: "Working", needs_you: "Ready for you", done: "Done", failed: "Stopped" };
const jobTitle = (j: JobInfo) => j.task.split("\n")[0].slice(0, 80) || `${j.role} job`;
const hhmm = (secs: number) => (secs > 0 ? new Date(secs * 1000).toLocaleTimeString([], { hour: "2-digit", minute: "2-digit" }) : "");

/** Server-side jobs and today's done list, read on open, after each change, and every 30 s while the panel is shown. */
export function useJobs(trigger: unknown): [JobsView | null, () => void] {
  const [view, setView] = useState<JobsView | null>(null);
  const load = () => { getJobs().then(setView).catch(() => {}); };
  useEffect(() => {
    load();
    const t = window.setInterval(load, 30_000);
    return () => window.clearInterval(t);
  }, [trigger]);
  return [view, load];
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

/** Layout A's right panel: Needs you / Working / Done, from today's Needs-you data and the backlog's active items. */
export default function TasksPanel({ data, refresh, onAsk, run, full }: { data: NeedsYou | null; refresh: () => void; onAsk: (p: string) => void; run: LiveRun; full?: boolean }) {
  const [tab, setTab] = useState<Tab>(() => (localStorage.getItem("loki.tasks.tab") as Tab) || "needs");
  const pick = (t: Tab) => { setTab(t); localStorage.setItem("loki.tasks.tab", t); };
  const [jobs, reloadJobs] = useJobs(data);
  const done = jobs?.done ?? [];
  const openJobs = jobs?.jobs ?? [];
  const [busy, setBusy] = useState<string | null>(null);

  const needs = data?.items ?? [];
  const active = ((briefingOf(data, "backlog")?.data as { items?: BItem[] } | undefined)?.items ?? []).filter((i) => i.sprint === "active");

  async function decide(it: NeedsItem, action: "done" | "not_now") {
    setBusy(it.id);
    try {
      await decideNeedsYou(it, action);
      refresh();
      reloadJobs();
    } finally {
      setBusy(null);
    }
  }

  const counts: Record<Tab, number> = { needs: needs.length, working: active.length + openJobs.length + (run ? 1 : 0), done: done.length };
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
        {!data && <div className="tp-empty">Loading…</div>}
        {data && tab === "needs" && (needs.length === 0 ? <div className="tp-empty">Nothing needs you right now.</div> : needs.map((it) => (
          <article key={it.id} className="tp-card">
            <div className="tp-title">{it.title}</div>
            {(it.next_action || it.why) && <div className="tp-sub">{it.next_action || it.why}</div>}
            <div className="tp-meta">{it.source}{it.when ? ` · ${it.when}` : ""}</div>
            <div className="tp-acts">
              <button type="button" className="loki-chipbtn" disabled={busy === it.id} onClick={() => void decide(it, "done")}>Done</button>
              <button type="button" className="loki-chipbtn" disabled={busy === it.id} onClick={() => void decide(it, "not_now")}>Not now</button>
              <button type="button" className="loki-chipbtn" onClick={() => onAsk(`Help me with "${it.title}".${it.next_action ? ` Next action: ${it.next_action}.` : ""}`)}>Ask Loki</button>
            </div>
          </article>
        )))}
        {data && tab === "working" && (
          <>
            {run && (
              <article className="tp-card tp-run">
                <button type="button" className="tp-title tp-link" onClick={run.onOpen}>{run.title}</button>
                <div className="tp-sub">{run.status}</div>
                <ProgressBar value={runProgress(run.elapsedSec, run.steps)} label="Loki's progress" />
                <div className="tp-meta">{run.elapsedSec}s · {run.steps} step{run.steps === 1 ? "" : "s"}</div>
              </article>
            )}
            {openJobs.map((j) => (
              <article key={j.id} className="tp-card tp-run">
                <button type="button" className="tp-title tp-link" onClick={() => navigate(`/chat/${encodeURIComponent(j.session_id)}`)}>{jobTitle(j)}</button>
                <div className="tp-sub">{jobState[j.status]}{j.note ? ` · ${j.note}` : ""}</div>
                <div className="tp-meta">{j.role} · started {hhmm(j.created)}</div>
              </article>
            ))}
            {active.map((i) => (
              <article key={`${i.area}/${i.name}`} className="tp-card">
                <div className="tp-title">{i.name}</div>
                {i.next_action && <div className="tp-sub">{i.next_action}</div>}
                <div className="tp-meta">{i.area}{i.status ? ` · ${i.status}` : ""} · this sprint</div>
              </article>
            ))}
            {!run && active.length === 0 && openJobs.length === 0 && <div className="tp-empty">Nothing in progress. Active sprint items show here.</div>}
            <button type="button" className="tp-more" onClick={() => navigate("/b/backlog")}>Open the backlog</button>
          </>
        )}
        {data && tab === "done" && (done.length === 0 ? <div className="tp-empty">Items you mark done today, and finished jobs, show here.</div> : done.map((d) => (
          <article key={`${d.kind}/${d.id}`} className="tp-card tp-done">
            {d.session_id ? <button type="button" className="tp-title tp-link" onClick={() => navigate(`/chat/${encodeURIComponent(d.session_id ?? "")}`)}>{d.title}</button> : <div className="tp-title">{d.title}</div>}
            <div className="tp-meta">{d.kind === "job" ? "job · " : ""}{hhmm(d.at)}</div>
          </article>
        )))}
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
