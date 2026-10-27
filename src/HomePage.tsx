import { useEffect, useState } from "react";
import Carousel, { type CardData } from "./Carousel";
import { Icon } from "./Icons";
import { navigate, slugOf } from "./router";
import { BRIEF_NAMES } from "./TopNav";
import type { NeedsYou } from "./transport";

function weekDays(date: string): { label: string; day: number; today: boolean }[] {
  const [y, m, d] = date.split("-").map(Number);
  const base = new Date(y, m - 1, d);
  const monday = new Date(base);
  monday.setDate(base.getDate() - ((base.getDay() + 6) % 7));
  return Array.from({ length: 7 }, (_, i) => {
    const x = new Date(monday);
    x.setDate(monday.getDate() + i);
    return { label: x.toLocaleDateString([], { weekday: "short" }), day: x.getDate(), today: x.getDate() === d && x.getMonth() === m - 1 };
  });
}

function useClock() {
  const [now, setNow] = useState(() => new Date());
  useEffect(() => {
    const t = window.setInterval(() => setNow(new Date()), 15000);
    return () => window.clearInterval(t);
  }, []);
  return now;
}

/** `/` — the landing page: a carousel of briefing cards, with Needs you one tap away. */
export default function HomePage({ data, error }: { data: NeedsYou | null; error: string | null }) {
  const now = useClock();
  const briefs = data?.briefings ?? [];
  const cards: CardData[] = briefs.map((b) => ({ id: b.id, kind: b.kind, title: b.title, blurb: b.blurb, pill: `${BRIEF_NAMES[b.kind] ?? "Briefing"} · ${b.pill}` }));
  const days = data ? weekDays(data.date) : [];
  const time = now.toLocaleTimeString([], { hour: "numeric", minute: "2-digit" });
  const dateLabel = now.toLocaleDateString([], { weekday: "long", month: "long", day: "numeric" });
  const needs = data?.items.length ?? 0;

  return (
    <div className="loki-home">
      <header className="loki-home-top">
        <div className="loki-home-brand">
          <img src="/loki.svg?v=2" alt="" width={26} height={26} />
          <span>Loki</span>
          <span className="loki-home-sep">/</span>
          <b>Home</b>
        </div>
        <div className="loki-home-clock">
          <span className="loki-home-time">{time}</span>
          <span className="loki-home-date">{dateLabel}</span>
        </div>
      </header>

      <div className="loki-home-week">
        {days.map((d) => (
          <div key={d.label + d.day} className={`loki-home-day ${d.today ? "loki-home-today" : ""}`}>
            <small>{d.label}</small> {d.day}
          </div>
        ))}
        <button type="button" className={`loki-home-needs ${needs ? "has" : ""}`} onClick={() => navigate("/needs")} title="Open Needs you">
          <b>Needs you</b>
          <small>{needs} item{needs === 1 ? "" : "s"} →</small>
        </button>
      </div>

      {data?.state.note && <p className="loki-home-note">{data.state.note}</p>}
      {error && <p className="loki-home-err">{error}</p>}

      <Carousel cards={cards} emptyText={data ? "No briefings today" : "Loading…"} onOpen={(c) => navigate(`/b/${slugOf(c.kind)}`)} />

      {data && (data.hidden_by_capacity > 0 || data.snoozed > 0) && (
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
            ["/reports", "reports", "Reports"],
            ["/lessons", "lessons", "Lessons"],
            ["/settings", "settings", "Settings"],
          ] as [string, "home" | "chat" | "reports" | "lessons" | "settings", string][]
        ).map(([to, icon, label]) => (
          <button type="button" key={to} className={to === "/" ? "on" : ""} onClick={() => navigate(to)} title={label} aria-label={label}>
            <Icon name={icon} />
          </button>
        ))}
      </nav>
    </div>
  );
}
