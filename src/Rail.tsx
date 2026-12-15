import { useState, type MouseEvent } from "react";
import { useCalm } from "./calm";
import { useBreachUnread } from "./BreachWatch";
import { navigate, type Route } from "./router";
import type { NeedsYou } from "./transport";

/** Line icons (24×24, stroke = currentColor) for the rail and tab bar. */
const PATHS: Record<string, string> = {
  home: "M3 11l9-7 9 7M5 10v10h14V10M10 20v-6h4v6",
  chat: "M4 5h16v11H9l-5 4z",
  today: "M3 5h18v16H3zM3 10h18M8 3v4M16 3v4M8 15l2.5 2.5L16 13",
  needs: "M12 3l9 16H3zM12 10v4M12 17h.01",
  library: "M4 4h4v16H4zM10 4h4v16h-4zM16 5l3.5-1 3 15.5-3.5 1z",
  mail: "M3 5h18v14H3zM3 7l9 6 9-6",
  news: "M12 3a9 9 0 1 0 0 18 9 9 0 0 0 0-18zM3 12h18M12 3c3 3.5 3 14.5 0 18M12 3c-3 3.5-3 14.5 0 18",
  network: "M4 4h16v7H4zM4 13h16v7H4zM8 7.5h.01M8 16.5h.01",
  fitness: "M3 12h3l2-5 4 10 2-5h7",
  weather: "M7 18h10a4 4 0 0 0 0-8 6 6 0 0 0-11.5 1.5A3.3 3.3 0 0 0 7 18z",
  leads: "M11 4a7 7 0 1 0 0 14 7 7 0 0 0 0-14zM20 20l-4-4",
  routines: "M4 12a8 8 0 0 1 14-5.3M20 12a8 8 0 0 1-14 5.3M18 3v4h-4M6 21v-4h4",
  improve: "M12 3v3M12 18v3M3 12h3M18 12h3M5.6 5.6l2.1 2.1M16.3 16.3l2.1 2.1M5.6 18.4l2.1-2.1M16.3 7.7l2.1-2.1M12 9a3 3 0 1 0 0 6 3 3 0 0 0 0-6z",
  settings: "M4 6h10M18 6h2M4 12h4M12 12h8M4 18h12M16 4a2 2 0 1 0 0 4 2 2 0 0 0 0-4zM10 10a2 2 0 1 0 0 4 2 2 0 0 0 0-4zM18 16a2 2 0 1 0 0 4 2 2 0 0 0 0-4z",
  backlog: "M4 5h16v4H4zM6 9v10h12V9M10 13h4",
  workflows: "M5 4h4v4H5zM15 16h4v4h-4zM7 8v4a2 2 0 0 0 2 2h6a2 2 0 0 1 2 2",
  trends: "M3 17l6-6 4 4 8-8M15 7h6v6",
  signals: "M12 12h.01M8.5 8.5a5 5 0 0 0 0 7M15.5 8.5a5 5 0 0 1 0 7M5.6 5.6a9 9 0 0 0 0 12.8M18.4 5.6a9 9 0 0 1 0 12.8",
  zotero: "M4 5a2 2 0 0 1 2-2h12v18H6a2 2 0 0 1-2-2zM4 17a2 2 0 0 1 2-2h12M9 7h6",
  meeting: "M12 3a3 3 0 0 1 3 3v5a3 3 0 0 1-6 0V6a3 3 0 0 1 3-3zM6 11a6 6 0 0 0 12 0M12 17v4M8 21h8",
  calm: "M12 21c-4-3-7-6.5-7-10.5A7 7 0 0 1 12 4a7 7 0 0 1 7 6.5c0 4-3 7.5-7 10.5zM12 4v17",
  breach: "M12 3l8 3v6c0 5-3.5 8-8 9-4.5-1-8-4-8-9V6zM12 8v5M12 16h.01",
  wrench: "M14.7 6.3a4 4 0 0 0-5.4 5.4L3 18l3 3 6.3-6.3a4 4 0 0 0 5.4-5.4l-2.6 2.6-2.4-.6-.6-2.4z",
  more: "M5 12h.01M12 12h.01M19 12h.01",
  week: "M3 5h18v16H3zM3 10h18M8 3v4M16 3v4M7 14h2M11 14h2M15 14h2M7 17h2M11 17h2",
};

export function RailIcon({ name, size = 21 }: { name: string; size?: number }) {
  return (
    <svg className="rail-ico" width={size} height={size} viewBox="0 0 24 24" fill="none" stroke="currentColor" strokeWidth={1.7} strokeLinecap="round" strokeLinejoin="round" aria-hidden="true">
      <path d={PATHS[name] ?? PATHS.more} />
    </svg>
  );
}

type Item = { key: string; label: string; href: string; on: (r: Route, today: string) => boolean };
const brief = (slug: string) => (r: Route) => r.name === "brief" && r.slug === slug;

const MAIN: Item[] = [
  { key: "home", label: "Home", href: "/", on: (r) => r.name === "home" },
  { key: "chat", label: "Chat", href: "/chat", on: (r) => r.name === "chat" },
  { key: "today", label: "Today", href: "/day", on: (r, t) => r.name === "routine" || (r.name === "day" && (r.date === "" || r.date === t)) },
  { key: "needs", label: "Needs you", href: "/needs", on: (r) => r.name === "needs" || r.name === "needslist" },
];
const KNOW: Item[] = [
  { key: "library", label: "Library", href: "/library", on: (r) => r.name === "library" },
  { key: "mail", label: "Mail", href: "/mail", on: (r) => r.name === "maildash" || r.name === "mailreview" },
  { key: "news", label: "News", href: "/news", on: (r) => r.name === "newsdash" },
  { key: "fitness", label: "Fitness", href: "/b/training", on: (r) => brief("training")(r) || brief("rhythm")(r) },
  { key: "weather", label: "Weather", href: "/b/weather", on: brief("weather") },
  { key: "network", label: "Network", href: "/b/network", on: brief("network") },
  { key: "trends", label: "Trends", href: "/b/trends", on: brief("trends") },
  { key: "zotero", label: "Zotero", href: "/b/zotero", on: brief("zotero") },
];
const PLAN: Item[] = [
  { key: "meeting", label: "Meeting", href: "/meeting", on: (r) => r.name === "meeting" },
  { key: "week", label: "Week", href: "/b/week", on: (r, t) => brief("week")(r) || (r.name === "day" && r.date !== "" && r.date !== t) },
  { key: "backlog", label: "Backlog", href: "/b/backlog", on: brief("backlog") },
  { key: "routines", label: "Routines", href: "/routines", on: (r) => r.name === "routines" },
  { key: "breach", label: "Breach Watch", href: "/breach", on: (r) => r.name === "breach" },
  { key: "workflows", label: "Workflows", href: "/b/workflows", on: brief("workflows") },
];
const SYS: Item[] = [
  { key: "improve", label: "Improve", href: "/improve", on: (r) => r.name === "improve" || r.name === "reports" || r.name === "lessons" },
  { key: "settings", label: "Settings", href: "/settings", on: (r) => r.name === "settings" },
];
const TABS = ["home", "chat", "today", "needs", "library"];

/** The app's navigation: an icon rail down the left on a computer, a tab bar along the bottom on a phone
 *  (five tabs plus "more", which opens every other page as a labelled grid). Hover or long-press shows names. */
export default function Rail({ route, data, onTroubleshoot }: { route: Route; data: NeedsYou | null; onTroubleshoot: () => void }) {
  const today = data?.date ?? "";
  const waiting = data?.items.length ?? 0;
  const breaches = useBreachUnread();
  // One floating label beside the hovered icon. The rail scrolls on short windows, which would clip a label
  // inside each button; native title tooltips don't show in the Linux desktop webview.
  const [tip, setTip] = useState<{ label: string; y: number } | null>(null);
  const hover = (label: string) => ({
    onMouseEnter: (e: MouseEvent<HTMLElement>) => { const r = e.currentTarget.getBoundingClientRect(); setTip({ label, y: r.top + r.height / 2 }); },
    onMouseLeave: () => setTip(null),
    onFocus: (e: { currentTarget: HTMLElement }) => { const r = e.currentTarget.getBoundingClientRect(); setTip({ label, y: r.top + r.height / 2 }); },
    onBlur: () => setTip(null),
  });
  const [sheet, setSheet] = useState(false);
  const [calm, toggleCalm] = useCalm();
  const go = (href: string) => { setSheet(false); navigate(href); };
  const btn = (it: Item, tipped = false) => (
    <button type="button" key={it.key} className={`rail-btn ${it.on(route, today) ? "on" : ""}`} onClick={() => go(it.href)} aria-label={it.label} {...(tipped ? hover(it.label) : { title: it.label })}>
      <RailIcon name={it.key} />
      {it.key === "needs" && waiting > 0 && <span className="rail-badge">{waiting}</span>}
      {it.key === "breach" && breaches > 0 && <span className="rail-badge">{breaches}</span>}
    </button>
  );
  const all = [...MAIN, ...KNOW, ...PLAN, ...SYS];
  const rest = all.filter((it) => !TABS.includes(it.key));
  return (
    <>
      <nav className="rail" aria-label="Main">
        <button type="button" className="rail-brand" onClick={() => go("/")} title="Loki" aria-label="Loki home"><img src="/loki.svg?v=2" alt="" width={34} height={34} /></button>
        {MAIN.map((it) => btn(it, true))}
        <span className="rail-sep" />
        {KNOW.map((it) => btn(it, true))}
        <span className="rail-sep" />
        {PLAN.map((it) => btn(it, true))}
        <span className="rail-grow" />
        <button type="button" className={`rail-btn ${calm ? "on" : ""}`} onClick={toggleCalm} aria-pressed={calm} aria-label="Calm layout" {...hover(calm ? "Calm layout: on" : "Calm layout")}><RailIcon name="calm" /></button>
        <button type="button" className="rail-btn" onClick={onTroubleshoot} aria-label="Troubleshoot" {...hover("Troubleshoot")}><RailIcon name="wrench" /></button>
        {SYS.map((it) => btn(it, true))}
      </nav>
      {tip && <span className="rail-tip" style={{ top: tip.y }} aria-hidden="true">{tip.label}</span>}
      <nav className="tabbar" aria-label="Main">
        {all.filter((it) => TABS.includes(it.key)).map((it) => btn(it))}
        <button type="button" className={`rail-btn ${sheet || rest.some((it) => it.on(route, today)) ? "on" : ""}`} onClick={() => setSheet(!sheet)} aria-expanded={sheet} title="More" aria-label="More pages"><RailIcon name="more" /></button>
      </nav>
      {sheet && (
        <div className="tab-sheet" role="dialog" aria-label="All pages" onClick={() => setSheet(false)}>
          <div className="tab-sheet-grid" onClick={(e) => e.stopPropagation()}>
            {rest.map((it) => (
              <button type="button" key={it.key} className={`tab-sheet-btn ${it.on(route, today) ? "on" : ""}`} onClick={() => go(it.href)}>
                <RailIcon name={it.key} size={24} /><span>{it.label}</span>
              </button>
            ))}
            <button type="button" className={`tab-sheet-btn ${calm ? "on" : ""}`} aria-pressed={calm} onClick={toggleCalm}><RailIcon name="calm" size={24} /><span>{calm ? "Calm: on" : "Calm layout"}</span></button>
            <button type="button" className="tab-sheet-btn" onClick={() => { setSheet(false); onTroubleshoot(); }}><RailIcon name="wrench" size={24} /><span>Troubleshoot</span></button>
          </div>
        </div>
      )}
    </>
  );
}
