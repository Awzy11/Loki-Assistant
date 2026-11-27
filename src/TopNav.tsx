import MainNav from "./MainNav";
import { navigate, type Route } from "./router";
import type { NeedsYou } from "./transport";

export { BRIEF_NAMES } from "./NavStrip";

/** Along the top of every page except Home: the logo (→ Home) and app pages, then the week + pages strip. */
export default function TopNav({ route, data, onTroubleshoot }: { route: Route; data: NeedsYou | null; onTroubleshoot: () => void }) {
  return (
    <header className="loki-topnav">
      <div className="loki-topnav-row">
        <button type="button" className="loki-topnav-brand" onClick={() => navigate("/")} title="Home" aria-label="Home">
          <img src="/loki.svg?v=2" alt="" width={28} height={28} />
          <span>Loki</span>
        </button>
        <MainNav route={route} data={data} onTroubleshoot={onTroubleshoot} />
      </div>
    </header>
  );
}
