import { useCallback, useEffect, useState } from "react";
import { TaskAnswers } from "../NeedsYou";
import { navigate } from "../router";
import { getMainOverview, type MainOverview } from "../transport";

/** The main chat's overview, refreshed every 15 s and when a turn ends. `null` until loaded or when the server is older. */
export function useMainOverview(tick: unknown): [MainOverview | null, () => void] {
  const [ov, setOv] = useState<MainOverview | null>(null);
  const load = useCallback(() => { getMainOverview().then(setOv).catch(() => setOv(null)); }, []);
  useEffect(() => {
    load();
    const t = window.setInterval(load, 15000);
    return () => window.clearInterval(t);
  }, [load, tick]);
  return [ov, load];
}

const ORIGIN: Record<string, string> = { home: "Home", voice: "Voice note", sidebar: "Sidebar", cli: "CLI", task: "Task", manual: "Chat", web: "Chat", api: "Chat", desktop: "Desktop" };
const originLabel = (o: string) => (o.startsWith("space:") ? `Space · ${o.slice(6)}` : ORIGIN[o] ?? o);
const ago = (t: number) => {
  if (!t) return "earlier";
  const m = Math.max(0, Math.round((Date.now() / 1000 - t) / 60));
  return m < 1 ? "just now" : m < 60 ? `${m} min ago` : m < 1440 ? `${Math.round(m / 60)} h ago` : `${Math.round(m / 1440)} d ago`;
};

/** The main chat's side panel: what waits on you, the open chats under it, and what finished today. Titles and status only. */
export default function MainPanel({ ov, refresh, full }: { ov: MainOverview; refresh: () => void; full?: boolean }) {
  const needs = ov.needs ?? [];
  const active = ov.active ?? [];
  const done = ov.done_today ?? [];
  return (
    <aside className={`tp mp${full ? " tp-full" : ""}`} aria-label="Threads">
      <div className="tp-h">Threads</div>
      <div className="tp-body">
        <div className="mp-head">Needs you <span className="tp-n">{needs.length}</span></div>
        {needs.length === 0 && <div className="tp-empty">Nothing is waiting on you.</div>}
        {needs.map((n) => (
          <article key={n.id} className="tp-card">
            <button type="button" className="tp-title tp-link" onClick={() => n.link && navigate(n.link)}>{n.title}</button>
            <div className="tp-sub">{n.why}</div>
            <TaskAnswers item={n} onDone={refresh} className="tp-acts" />
          </article>
        ))}
        <div className="mp-head">Active <span className="tp-n">{active.length}</span></div>
        {active.length === 0 && <div className="tp-empty">No open chats report here yet.</div>}
        {active.map((c) => (
          <button type="button" key={c.session_id} className="tp-card mp-chat" onClick={() => navigate(`/chat/${encodeURIComponent(c.session_id)}`)}>
            <span className="tp-title">{c.title}{c.local && <span className="sm-local" title="Kept on the local model">local</span>}</span>
            <span className="tp-meta">{originLabel(c.origin)} · {ago(c.updated)}{c.open_tasks ? ` · ${c.open_tasks} task${c.open_tasks > 1 ? "s" : ""}` : ""}</span>
          </button>
        ))}
        <div className="mp-head">Done today <span className="tp-n">{done.length}</span></div>
        {done.length === 0 && <div className="tp-empty">Nothing finished yet today.</div>}
        {done.map((d, i) => (
          <button type="button" key={`${d.link}-${i}`} className="tp-card mp-chat mp-done" onClick={() => navigate(d.link)}>
            <span className="tp-title">{d.title}</span>
            <span className="tp-meta">{d.kind === "chat" ? "Chat closed" : "Task done"}</span>
          </button>
        ))}
      </div>
    </aside>
  );
}
