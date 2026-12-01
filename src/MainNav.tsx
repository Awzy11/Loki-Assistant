import { useState } from "react";
import NavStrip from "./NavStrip";
import { navigate, type Route } from "./router";
import type { NeedsYou } from "./transport";

const isPrimary = (route: Route, today: string) =>
  route.name === "home" || route.name === "chat" || route.name === "needs" || route.name === "needslist" || route.name === "routine" || route.name === "routines" || (route.name === "day" && (route.date === "" || route.date === today));

/** Three everyday pages up front; the week and every other page sit behind "More" (open when you are on one of them). */
export default function MainNav({ route, data, onTroubleshoot }: { route: Route; data: NeedsYou | null; onTroubleshoot?: () => void }) {
  const today = data?.date ?? "";
  const [open, setOpen] = useState(false);
  const secondary = !isPrimary(route, today);
  const expanded = open || secondary;
  const cls = (on: boolean) => (on ? "on" : "");
  const waiting = data?.items.length ?? 0;
  return (
    <>
      <nav className="loki-topnav-links loki-mainnav" aria-label="Main">
        <button type="button" className={cls(route.name === "chat")} onClick={() => navigate("/chat")}>Chat</button>
        <button type="button" className={cls(route.name === "routine" || (route.name === "day" && (route.date === "" || route.date === today)))} onClick={() => navigate("/day")}>Today</button>
        <button type="button" className={cls(route.name === "routines")} onClick={() => navigate("/routines")}>Routines</button>
        <button type="button" className={cls(route.name === "needs" || route.name === "needslist")} onClick={() => navigate("/needs")}>
          Needs you{waiting > 0 ? ` (${waiting})` : ""}
        </button>
        <button type="button" className={cls(secondary)} aria-expanded={expanded} onClick={() => setOpen(!expanded)}>More {expanded ? "▴" : "▾"}</button>
      </nav>
      {expanded && (
        <div className="loki-more">
          <nav className="loki-topnav-links" aria-label="App">
            <button type="button" className={cls(route.name === "improve" || route.name === "reports" || route.name === "lessons")} onClick={() => navigate("/improve")}>Improve</button>
            <button type="button" className={cls(route.name === "settings")} onClick={() => navigate("/settings")}>Settings</button>
            {onTroubleshoot && <button type="button" onClick={onTroubleshoot} title="Have Claude look at this chat, its logs and this screen">Troubleshoot</button>}
          </nav>
          <NavStrip data={data} route={route} />
        </div>
      )}
    </>
  );
}
