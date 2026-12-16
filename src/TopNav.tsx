import NavStrip from "./NavStrip";
import { SpaceTabs, spaceOf } from "./Rail";
import { type Route } from "./router";
import type { NeedsYou } from "./transport";

export { BRIEF_NAMES } from "./NavStrip";

const TITLES: Record<string, string> = {
  chat: "Chat", day: "Today", routine: "Routine", routines: "Routines", breach: "Breach Watch", needs: "Needs you", needslist: "Needs you", brief: "Briefing",
  mailreview: "Mail review", maildash: "Mail", newsdash: "News", leadsdash: "Leads", meeting: "Meeting", fitness: "Fitness", improve: "Improve", reports: "Reports", lessons: "Lessons",
  settings: "Settings", library: "Library",
};

/** Above every page except Home: a breadcrumb, and the week strip on the day and briefing pages. Navigation itself is the rail (`Rail`). */
export default function TopNav({ route, data, onTroubleshoot }: { route: Route; data: NeedsYou | null; onTroubleshoot?: () => void }) {
  // The week strip only where days are the subject; elsewhere it was one more row of things to read.
  const week = route.name === "day" || route.name === "routine" || (route.name === "brief" && route.slug === "week");
  const sp = spaceOf(route, data?.date ?? "");
  const page = sp?.items.find((it) => it.on(route, data?.date ?? ""))?.label ?? TITLES[route.name] ?? "";
  return (
    <header className="loki-topnav">
      <div className="loki-topnav-row crumb">
        <span className="crumb-sys">LOKI</span><span className="crumb-sep">//</span>{sp && sp.label !== page && <><span className="crumb-space">{sp.label}</span><span className="crumb-sep">//</span></>}<b>{page}</b>
      </div>
      <SpaceTabs route={route} data={data} onTroubleshoot={onTroubleshoot ?? (() => {})} />
      {week && <NavStrip data={data} route={route} />}
    </header>
  );
}
