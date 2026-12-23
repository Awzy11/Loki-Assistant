import { useCallback, useEffect, useState, type ReactNode } from "react";
import { TaskAnswers } from "../NeedsYou";
import { navigate } from "../router";
import { getChatThreads, type ChatThreads } from "../transport";
import { spaceByKey } from "./spaces";

/** Three levels (`[main] levels`): the Threads list of the chat on screen, refreshed every 15 s and when a turn ends. */
export function useChatThreads(sessionId: string | null, on: boolean, tick: unknown): [ChatThreads | null, () => void] {
  const [ov, setOv] = useState<ChatThreads | null>(null);
  const load = useCallback(() => {
    if (!on || !sessionId) return setOv(null);
    getChatThreads(sessionId).then(setOv).catch(() => setOv(null));
  }, [sessionId, on]);
  useEffect(() => {
    load();
    if (!on || !sessionId) return;
    const t = window.setInterval(load, 15000);
    return () => window.clearInterval(t);
  }, [load, tick, on, sessionId]);
  return [ov, load];
}

const STATUS: Record<string, string> = { queued: "Queued", working: "Running", needsyou: "Waiting on you", chat: "Chat" };
const ago = (t: number) => {
  if (!t) return "earlier";
  const m = Math.max(0, Math.round((Date.now() / 1000 - t) / 60));
  return m < 1 ? "just now" : m < 60 ? `${m} min ago` : m < 1440 ? `${Math.round(m / 60)} h ago` : `${Math.round(m / 1440)} d ago`;
};

/** Opens a space's chat (the Chat tab of its page). */
export function openSpaceChat(key: string) {
  localStorage.setItem(`loki.space.${key}.tab`, "chat");
  navigate(`/s/${key}`);
}

/** What waits on you under this chat, its spaces (in Main), its open chats and tasks, and what finished today. */
export function ThreadsList({ ov, refresh }: { ov: ChatThreads; refresh: () => void }) {
  const needs = ov.needs ?? [];
  const active = ov.active ?? [];
  const done = ov.done_today ?? [];
  const spaces = ov.spaces ?? [];
  return (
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
      {spaces.length > 0 && <div className="mp-head">Spaces <span className="tp-n">{spaces.length}</span></div>}
      {spaces.map((s) => (
        <button type="button" key={s.space} className="tp-card mp-chat" onClick={() => openSpaceChat(s.space)}>
          <span className="tp-title">{spaceByKey(s.space)?.label ?? s.space}{s.local && <span className="sm-local" title="Kept on the local model">local</span>}</span>
          <span className="tp-meta">{s.waiting ? `${s.waiting} waiting on you` : "Nothing waiting"}</span>
        </button>
      ))}
      <div className="mp-head">Active <span className="tp-n">{active.length}</span></div>
      {active.length === 0 && <div className="tp-empty">No open threads here yet.</div>}
      {active.map((c) => (
        <button type="button" key={c.session_id} className="tp-card mp-chat" onClick={() => (c.kind === "space" && c.space ? openSpaceChat(c.space) : navigate(`/chat/${encodeURIComponent(c.session_id)}`))}>
          <span className="tp-title">
            <span className={`th-dot ${c.waiting ? "wait" : c.status === "working" || c.status === "queued" ? "run" : "idle"}`} aria-hidden="true" />
            {c.title}{c.local && <span className="sm-local" title="Kept on the local model">local</span>}
          </span>
          <span className="tp-meta">{c.kind === "task" ? `Task · ${STATUS[c.status] ?? c.status}` : c.kind === "space" ? "Space chat" : "Chat"} · {ago(c.updated)}{c.open_tasks ? ` · ${c.open_tasks} task${c.open_tasks > 1 ? "s" : ""}` : ""}</span>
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
  );
}

export type PanelTab = "threads" | "details";

/** The computer's right panel with three levels on: Threads · Details tabs in every chat (C9), and a thin rail with the
 * waiting count when it's closed. `Ctrl+.` opens Threads, or closes the panel when Threads is showing. */
export function RightPanel({ ov, refresh, details, tab, setTab, collapsed, setCollapsed }: { ov: ChatThreads; refresh: () => void; details: ReactNode; tab: PanelTab; setTab: (t: PanelTab) => void; collapsed: boolean; setCollapsed: (c: boolean) => void }) {
  useEffect(() => {
    const onKey = (e: KeyboardEvent) => {
      if (!(e.ctrlKey || e.metaKey) || e.key !== ".") return;
      e.preventDefault();
      if (collapsed) {
        setCollapsed(false);
        setTab("threads");
      } else if (tab === "threads") setCollapsed(true);
      else setTab("threads");
    };
    window.addEventListener("keydown", onKey);
    return () => window.removeEventListener("keydown", onKey);
  }, [collapsed, tab, setTab, setCollapsed]);
  const waiting = ov.waiting ?? 0;
  if (collapsed) {
    return (
      <aside className="tp rp-rail" aria-label="Threads (closed)">
        <button type="button" className="rp-open" onClick={() => { setCollapsed(false); setTab("threads"); }} title="Open Threads (Ctrl+.)">
          <span className="rp-arrow" aria-hidden="true">‹</span>
          <span className="rp-word">Threads</span>
          {waiting > 0 && <span className="sm-count" aria-label={`${waiting} waiting on you`}>{waiting}</span>}
        </button>
      </aside>
    );
  }
  return (
    <aside className="tp rp" aria-label="Threads and details">
      <div className="tp-tabs rp-tabs" role="tablist">
        <button type="button" role="tab" aria-selected={tab === "threads"} className={`tp-tab${tab === "threads" ? " on" : ""}`} onClick={() => setTab("threads")} title="Ctrl+.">
          Threads {waiting > 0 && <span className="tp-n">{waiting}</span>}
        </button>
        <button type="button" role="tab" aria-selected={tab === "details"} className={`tp-tab${tab === "details" ? " on" : ""}`} onClick={() => setTab("details")}>Details</button>
        <button type="button" className="rp-close" onClick={() => setCollapsed(true)} title="Close the panel (Ctrl+.)" aria-label="Close the panel">›</button>
      </div>
      {tab === "threads" ? <ThreadsList ov={ov} refresh={refresh} /> : <div className="rp-details">{details}</div>}
    </aside>
  );
}
