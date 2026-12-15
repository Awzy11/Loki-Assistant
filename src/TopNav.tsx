import NavStrip from "./NavStrip";
import { type Route } from "./router";
import type { NeedsYou } from "./transport";

export { BRIEF_NAMES } from "./NavStrip";

const TITLES: Record<string, string> = {
  chat: "Chat", day: "Today", routine: "Routine", routines: "Routines", breach: "Breach Watch", needs: "Needs you", needslist: "Needs you", brief: "Briefing",
  mailreview: "Mail review", maildash: "Mail", newsdash: "News", leadsdash: "Leads", meeting: "Meeting", improve: "Improve", reports: "Reports", lessons: "Lessons",
  settings: "Settings", library: "Library",
};

/** Above every page except Home: a breadcrumb, and the week strip on the day and briefing pages. Navigation itself is the rail (`Rail`). */
export default function TopNav({ route, data }: { route: Route; data: NeedsYou | null; onTroubleshoot?: () => void }) {
  const week = route.name === "day" || route.name === "brief" || route.name === "routine";
  return (
    <header className="loki-topnav">
      <div className="loki-topnav-row crumb">
        <span className="crumb-sys">LOKI</span><span className="crumb-sep">//</span><b>{TITLES[route.name] ?? ""}</b>
      </div>
      {week && <NavStrip data={data} route={route} />}
    </header>
  );
}
