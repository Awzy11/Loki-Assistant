import { useEffect, useState } from "react";
import { plain } from "./plainTitle";
import type { PreviewLine } from "./Carousel";
import { Icon } from "./Icons";
import HomeDashboard from "./HomeDashboard";
import NowView, { SHOW_ALL_KEY } from "./NowView";
import BriefPanel from "./BriefPanel";
import { BRIEF_NAMES } from "./NavStrip";
import { briefingPrompt } from "./askPrompts";
import { navigate, slugOf } from "./router";
import { decideNeedsYou, type Briefing, type NeedsYou } from "./transport";

function isoWeek(d: Date) {
  const t = new Date(Date.UTC(d.getFullYear(), d.getMonth(), d.getDate()));
  const day = t.getUTCDay() || 7;
  t.setUTCDate(t.getUTCDate() + 4 - day);
  const y = new Date(Date.UTC(t.getUTCFullYear(), 0, 1));
  return `W${String(Math.ceil(((t.getTime() - y.getTime()) / 86400000 + 1) / 7)).padStart(2, "0")}`;
}

function useClock() {
  const [now, setNow] = useState(() => new Date());
  useEffect(() => {
    const t = window.setInterval(() => setNow(new Date()), 15000);
    return () => window.clearInterval(t);
  }, []);
  return now;
}

/** The cards Home shows unless "Show all cards" is on. */
const EVERYDAY: string[] = ["start", "shape", "week", "weather", "countdowns", "news", "mail", "finance", "trends"];
const SHOW_ALL = "loki_home_all";
function readShowAll() {
  try {
    return localStorage.getItem(SHOW_ALL) === "1";
  } catch {
    return false;
  }
}

/** Cards that show their most important rows on the card itself, and how many. */
const PREVIEW: Record<string, number> = { news: 4, trends: 4, finance: 4, mail: 4, weather: 3 };
const previewOf = (b: Briefing): PreviewLine[] | undefined => {
  const n = PREVIEW[b.kind];
  if (!n) return undefined;
  const lines = (b.rows ?? []).filter((r) => !r.heading && (r.head || r.text)).slice(0, n).map((r) => ({ head: r.head, text: r.text }));
  return lines.length ? lines : undefined;
};

const pageOf = (b: Briefing, today: string) => (b.kind === "shape" ? `/day/${today}` : `/b/${slugOf(b.kind)}`);

/** `/` — the landing page: a dashboard grid (focus now, top items that need you, briefing tiles) that reflows from one column on a phone to several on a computer. */
export default function HomePage({ data, error, onAsk, refresh }: { data: NeedsYou | null; error: string | null; onAsk: (prompt: string) => void; refresh?: () => void }) {
  const refreshNow = () => refresh?.();
  const now = useClock();
  const [showAll, setShowAll] = useState(() => readShowAll());
  const [everything, setEverything] = useState(() => {
    try {
      return localStorage.getItem(SHOW_ALL_KEY) === "1";
    } catch {
      return false;
    }
  });
  const setEv = (v: boolean) => {
    setEverything(v);
    try {
      localStorage.setItem(SHOW_ALL_KEY, v ? "1" : "0");
    } catch {
      /* private window */
    }
  };
  const all = data?.briefings ?? [];
  const everyday = all.filter((b) => EVERYDAY.includes(b.kind));
  // A vault with none of the everyday cards still gets its cards.
  const briefs = showAll || everyday.length === 0 ? all : everyday;
  const toggleAll = () => {
    setShowAll(!showAll);
    try {
      localStorage.setItem(SHOW_ALL, showAll ? "0" : "1");
    } catch {
      /* private window: the choice lasts until reload */
    }
  };
  const today = data?.date ?? "";
  const dateLabel = now.toLocaleDateString([], { day: "2-digit", month: "short", year: "numeric" }).toUpperCase();
  const find = (k: string) => all.find((b) => b.kind === k);
  const net = find("network");
  const wx = find("weather")?.blurb.split("·")[0]?.trim();
  const sleep = find("rhythm")?.blurb.match(/sleep ([\d.]+ h)/)?.[1];

  return (
    <div className="loki-home">
      <header className="hud">
        <div className="hud-clock">
          <span className="hud-time">{now.toLocaleTimeString([], { hour: "2-digit", minute: "2-digit", hour12: false })}</span>
          <span className="hud-date">{dateLabel} · {data?.weekday ?? ""} · {isoWeek(now)}</span>
        </div>
        <div className="hud-chips">
          {wx && <button type="button" className="hud-chip" onClick={() => navigate("/b/weather")}><b>{wx}</b></button>}
          {sleep && <button type="button" className="hud-chip" onClick={() => navigate("/b/rhythm")}>sleep <b>{sleep}</b></button>}
          <button type="button" className={`hud-chip ${(data?.items.length ?? 0) > 0 ? "warn" : "ok"}`} onClick={() => navigate("/needs")}><b>{data?.items.length ?? 0}</b> need you</button>
          {net && <button type="button" className={`hud-chip ${/quiet/i.test(net.blurb) ? "ok" : "warn"}`} onClick={() => navigate("/b/network")}>systems <b>{/quiet/i.test(net.blurb) ? "nominal" : net.blurb}</b></button>}
        </div>
      </header>

      {!everything && <NowView data={data} now={now} onShowAll={() => setEv(true)} />}
      {everything && <p className="now-back"><button type="button" className="now-chip ghost" onClick={() => setEv(false)}>Back to the calm view</button></p>}
      {everything && <BriefPanel today={today} />}


      {data?.state.note && <p className="loki-home-note">{data.state.note}</p>}
      {error && <p className="loki-home-err">{error}</p>}

      {everything && <HomeDashboard data={data} now={now} onAsk={onAsk} refresh={refreshNow} />}

      {everything && showAll && <section className="loki-dash" aria-label="All briefings">
        {(data?.focus.current || data?.focus.next) && (
          <div className="loki-dash-now">
            {data?.focus.current && <span><b>Now</b> {data.focus.current.start}–{data.focus.current.end} · {data.focus.current.what}</span>}
            {data?.focus.next && <span><b>Next</b> {data.focus.next.start} · {data.focus.next.what}</span>}
          </div>
        )}
        {(data?.items.length ?? 0) > 0 && (
          <article className="loki-tile loki-tile-needs">
            <header>
              <span className="loki-tile-pill">Needs you · {data!.items.length}</span>
              <button type="button" className="loki-tile-more" onClick={() => navigate("/needs")}>All ›</button>
            </header>
            <ul>
              {data!.items.slice(0, 3).map((it) => (
                <li key={it.id}>
                  <span className="loki-tile-row-text">{plain(it.title)}{it.when ? <small> · {it.when}</small> : null}</span>
                  <button type="button" className="loki-tile-done" title="Done" aria-label={`Done: ${it.title}`} onClick={() => void decideNeedsYou(it, "done").then(refreshNow).catch(() => {})}>✓</button>
                </li>
              ))}
            </ul>
          </article>
        )}
        {briefs.map((b) => {
          const lines = previewOf(b);
          return (
            <article className="loki-tile" key={b.id}>
              <header>
                <span className="loki-tile-pill">{BRIEF_NAMES[b.kind] ?? "Briefing"} · {b.pill}</span>
              </header>
              <h3><button type="button" onClick={() => navigate(pageOf(b, today))}>{b.title}</button></h3>
              {lines ? (
                <ul>
                  {lines.map((l, i) => (
                    <li key={i}><span className="loki-tile-row-text">{l.head ? <b>{l.head} </b> : null}{l.text}</span></li>
                  ))}
                </ul>
              ) : (
                b.blurb && <p>{b.blurb}</p>
              )}
              <footer>
                <button type="button" onClick={() => navigate(pageOf(b, today))}>Open</button>
                {b.kind !== "finance" && b.kind !== "mail" && <button type="button" onClick={() => onAsk(briefingPrompt(b))}>Ask Loki</button>}
                {b.link && <a href={b.link} target="_blank" rel="noreferrer">Source ↗</a>}
              </footer>
            </article>
          );
        })}
        {!data && <p className="loki-home-foot">Loading…</p>}
        {data && briefs.length === 0 && <p className="loki-home-foot">No briefings today</p>}
      </section>}

      {everything && all.length > 0 && (
        <p className="loki-home-foot">
          <button type="button" className="loki-home-all" onClick={toggleAll}>{showAll ? "Hide all briefings" : `All briefings (${all.length})`}</button>
        </p>
      )}

      {everything && data && (data.hidden_by_capacity > 0 || data.snoozed > 0) && (
        <p className="loki-home-foot">
          {data.hidden_by_capacity > 0 && `${data.hidden_by_capacity} more held back to keep today light. `}
          {data.snoozed > 0 && `${data.snoozed} set aside or deferred.`}
        </p>
      )}

      <nav className="loki-home-dock" aria-label="Loki">
        {(
          [
            ["/", "home", "Home"],
            ["/chat", "chat", "Chat"],
            ["/settings", "settings", "Settings"],
          ] as [string, "home" | "chat" | "settings", string][]
        ).map(([to, icon, label]) => (
          <button type="button" key={to} className={to === "/" ? "on" : ""} onClick={() => navigate(to)} title={label} aria-label={label}>
            <Icon name={icon} />
          </button>
        ))}
      </nav>
    </div>
  );
}
