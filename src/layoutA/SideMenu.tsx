import { useEffect, useState } from "react";
import { RailIcon } from "../Rail";
import { navigate, type Route } from "../router";
import type { NeedsYou, SessionSummary } from "../transport";
import { lastBackup, spaceStatus, SPACES_A } from "./spaces";

/** Is the Loki server answering? Checked once a minute; the result is shown as the server's health at the menu's foot. */
function useServerUp(): boolean | null {
  const [up, setUp] = useState<boolean | null>(null);
  useEffect(() => {
    let live = true;
    const check = () => fetch("/healthz").then((r) => live && setUp(r.ok)).catch(() => live && setUp(false));
    check();
    const t = window.setInterval(check, 60_000);
    return () => { live = false; window.clearInterval(t); };
  }, []);
  return up;
}

export const isTasks = (path: string) => path === "/tasks";
export const isSpaces = (path: string) => path === "/spaces";

/** Layout A's left menu: wordmark, the three main places, one entry per space with its status, server health at the
 *  foot. The Tasks count is neutral (UI rule 6: red is only for real failures). */
/** The old Conversations drawer, folded into the menu: the latest chats under Chat, more on request. */
function Recent({ sessions, currentId, onNew }: { sessions: SessionSummary[]; currentId: string | null; onNew: () => void }) {
  const [more, setMore] = useState(() => localStorage.getItem("loki.menu.recent.more") === "1");
  const flip = () => { const m = !more; setMore(m); localStorage.setItem("loki.menu.recent.more", m ? "1" : "0"); };
  const shown = sessions.slice(0, more ? 25 : 5);
  return (
    <div className="sm-recent">
      <button type="button" className="sm-new" onClick={onNew}>+ New chat</button>
      {shown.map((x) => (
        <button type="button" key={x.session_id} className={`sm-chat${x.session_id === currentId ? " on" : ""}`} title={x.title} onClick={() => navigate(`/chat/${encodeURIComponent(x.session_id)}`)}>
          {x.title}
          {x.local && <span className="sm-local" title="Kept on the local model">local</span>}
        </button>
      ))}
      {sessions.length > 5 && <button type="button" className="sm-new sm-more" onClick={flip}>{more ? "Show fewer" : `Show more (${Math.min(sessions.length, 25) - 5})`}</button>}
    </div>
  );
}

export default function SideMenu({ route, path, data, sessions, currentId, main, spaceWaiting, onNew }: { route: Route; path: string; data: NeedsYou | null; sessions: SessionSummary[]; currentId: string | null; main?: { id: string; waiting: number } | null; spaceWaiting?: Record<string, number>; onNew: () => void }) {
  const waiting = data?.items.length ?? 0;
  const up = useServerUp();
  const backup = lastBackup(data);
  const today = data?.date ?? "";
  const item = (key: string, label: string, icon: string, href: string, on: boolean, count?: number) => (
    <button type="button" key={key} className={`sm-item${on ? " on" : ""}`} aria-current={on ? "page" : undefined} onClick={() => navigate(href)}>
      <RailIcon name={icon} size={18} />
      <span className="sm-label">{label}</span>
      {count ? <span className="sm-count" aria-label={`${count} need you`}>{count}</span> : null}
    </button>
  );
  return (
    <nav className="sm" aria-label="Main">
      <button type="button" className="sm-brand" onClick={() => navigate("/chat")} aria-label="Loki">
        <img src="/loki.svg?v=2" alt="" width={26} height={26} />
        <span>LOKI</span>
      </button>
      <div className="sm-group">
        {main && item("main", "Main", "chat", `/chat/${encodeURIComponent(main.id)}`, route.name === "chat" && currentId === main.id, main.waiting)}
        {item("chat", "Chat", "chat", "/chat", route.name === "chat" && currentId !== main?.id)}
        {route.name === "chat" && <Recent sessions={sessions} currentId={currentId} onNew={onNew} />}
        {item("tasks", "Tasks", "needs", "/tasks", isTasks(path) || route.name === "needs" || route.name === "needslist", waiting)}
        {item("today", "Today", "today", "/day", route.name === "day" && (route.date === "" || route.date === today))}
      </div>
      <div className="sm-head">Spaces</div>
      <div className="sm-group sm-spaces">
        {SPACES_A.map((sp) => {
          const st = spaceStatus(data, sp);
          const on = path === `/s/${sp.key}`;
          return (
            <button type="button" key={sp.key} className={`sm-item${on ? " on" : ""}`} aria-current={on ? "page" : undefined} onClick={() => navigate(`/s/${sp.key}`)}>
              <RailIcon name={sp.icon} size={18} />
              <span className="sm-label">{sp.label}</span>
              {spaceWaiting?.[sp.key] ? <span className="sm-count" aria-label={`${spaceWaiting[sp.key]} need you`}>{spaceWaiting[sp.key]}</span> : st && <span className={`sm-status ${st.tone}`}>{st.text}</span>}
            </button>
          );
        })}
      </div>
      <div className="sm-grow" />
      <div className="sm-foot">
        <div className="sm-foot-row"><span className={`sm-dot ${up === null ? "dim" : up ? "ok" : "bad"}`} />loki-host <span className="sm-foot-v">{up === null ? "checking" : up ? "online" : "not answering"}</span></div>
        <div className="sm-foot-row"><span className={`sm-dot ${!backup ? "dim" : backup.ok ? "ok" : "warn"}`} />Backup <span className="sm-foot-v" title={backup?.text}>{backup?.text ?? "no data"}</span></div>
        <button type="button" className="sm-settings" onClick={() => navigate("/settings")}>Settings</button>
      </div>
    </nav>
  );
}

/** Phone width: a bottom tab bar in place of the menu and the right panel. */
export function BottomTabs({ route, path, data }: { route: Route; path: string; data: NeedsYou | null }) {
  const waiting = data?.items.length ?? 0;
  const today = data?.date ?? "";
  const tab = (key: string, label: string, icon: string, href: string, on: boolean, count?: number) => (
    <button type="button" key={key} className={`bt-tab${on ? " on" : ""}`} aria-current={on ? "page" : undefined} onClick={() => navigate(href)}>
      <RailIcon name={icon} size={20} />
      <span>{label}</span>
      {count ? <span className="sm-count bt-count">{count}</span> : null}
    </button>
  );
  return (
    <nav className="bt" aria-label="Main">
      {tab("chat", "Chat", "chat", "/chat", route.name === "chat")}
      {tab("tasks", "Tasks", "needs", "/tasks", isTasks(path), waiting)}
      {tab("today", "Today", "today", "/day", route.name === "day" && (route.date === "" || route.date === today))}
      {tab("spaces", "Spaces", "more", "/spaces", isSpaces(path) || path.startsWith("/s/"))}
    </nav>
  );
}

/** The phone's Spaces sheet: the same list as the menu, as big rows. */
export function SpacesList({ data }: { data: NeedsYou | null }) {
  return (
    <div className="spl">
      <p className="spl-lede">Each space is one tool with its own chat.</p>
      {SPACES_A.map((sp) => {
        const st = spaceStatus(data, sp);
        return (
          <button type="button" key={sp.key} className="spl-row" onClick={() => navigate(`/s/${sp.key}`)}>
            <RailIcon name={sp.icon} size={20} />
            <span className="sm-label">{sp.label}</span>
            {st && <span className={`sm-status ${st.tone}`}>{st.text}</span>}
          </button>
        );
      })}
    </div>
  );
}
