import { navigate, slugOf, type Route } from "./router";
import type { NeedsYou } from "./transport";

export const BRIEF_NAMES: Record<string, string> = {
  shape: "Today",
  week: "Week",
  countdowns: "Countdowns",
  rhythm: "Rhythm",
  news: "News",
  signals: "Signals",
  leads: "Leads",
  saved: "Saved",
  network: "Network",
  loki: "Loki",
};

/** The bar along the top of every page except Home: logo (→ Home), Needs you, the briefing pages, then the app pages. */
export default function TopNav({ route, data, onTroubleshoot }: { route: Route; data: NeedsYou | null; onTroubleshoot: () => void }) {
  const here = (name: Route["name"], slug?: string) => route.name === name && (slug === undefined || (route.name === "brief" && route.slug === slug));
  const cls = (on: boolean) => (on ? "on" : "");
  return (
    <header className="loki-topnav">
      <button type="button" className="loki-topnav-brand" onClick={() => navigate("/")} title="Home" aria-label="Home">
        <img src="/loki.svg?v=2" alt="" width={28} height={28} />
        <span>Loki</span>
      </button>
      <nav className="loki-topnav-links" aria-label="Pages">
        <button type="button" className={`loki-topnav-needs ${cls(here("needs") || here("needslist"))}`} onClick={() => navigate("/needs")}>
          Needs you{data ? ` (${data.items.length})` : ""}
        </button>
        {(data?.briefings ?? []).map((b) => (
          <button type="button" key={b.id} className={cls(here("brief", slugOf(b.kind)))} onClick={() => navigate(`/b/${slugOf(b.kind)}`)}>
            {BRIEF_NAMES[b.kind] ?? b.title}
          </button>
        ))}
        <span className="loki-topnav-sep" aria-hidden="true" />
        <button type="button" className={cls(here("chat"))} onClick={() => navigate("/chat")}>Chat</button>
        <button type="button" className={cls(here("reports"))} onClick={() => navigate("/reports")}>Reports</button>
        <button type="button" className={cls(here("lessons"))} onClick={() => navigate("/lessons")}>Lessons</button>
        <button type="button" className={cls(here("settings"))} onClick={() => navigate("/settings")}>Settings</button>
        <button type="button" onClick={onTroubleshoot} title="Have Claude look at this chat, its logs and this screen">Troubleshoot</button>
      </nav>
    </header>
  );
}
