import { useCallback, useEffect, useRef, useState } from "react";
import { artUrl } from "./art";
import { ActionPanel, KIND_LABELS } from "./NeedsYou";
import { getNeedsYou, type Briefing, type NeedsItem, type NeedsYou } from "./transport";

export type DockView = "chat" | "needs" | "needslist" | "reports" | "lessons" | "settings";

const ICONS: Record<string, string> = {
  home: "M3 11l9-8 9 8v9a1 1 0 0 1-1 1h-5v-6H9v6H4a1 1 0 0 1-1-1z",
  chat: "M21 15a2 2 0 0 1-2 2H8l-5 4V5a2 2 0 0 1 2-2h14a2 2 0 0 1 2 2z",
  reports: "M14 3H7a2 2 0 0 0-2 2v14a2 2 0 0 0 2 2h10a2 2 0 0 0 2-2V8zM14 3v5h5M9 13h6M9 17h6",
  lessons: "M4 5a2 2 0 0 1 2-2h13v16H6a2 2 0 0 0-2 2zM4 19a2 2 0 0 1 2-2h13",
  settings: "M4 6h10M18 6h2M4 12h4M12 12h8M4 18h12M20 18h0M16 4v4M10 10v4M18 16v4",
  list: "M9 6h12M9 12h12M9 18h12M4 6l1 1 2-2M4 12l1 1 2-2M4 18l1 1 2-2",
};

function Icon({ name }: { name: keyof typeof ICONS }) {
  return (
    <svg viewBox="0 0 24 24" width="22" height="22" fill="none" stroke="currentColor" strokeWidth="1.7" strokeLinecap="round" strokeLinejoin="round" aria-hidden="true">
      <path d={ICONS[name]} />
    </svg>
  );
}

type Card =
  | { type: "item"; id: string; kind: string; title: string; blurb: string; pill: string; item: NeedsItem }
  | { type: "brief"; id: string; kind: string; title: string; blurb: string; pill: string; brief: Briefing };

const BRIEF_LABEL: Record<string, string> = { shape: "Briefing · Today", week: "Briefing · Week", news: "Briefing · News", signals: "Briefing · Signals", leads: "Briefing · Leads" };

function buildCards(data: NeedsYou | null): Card[] {
  if (!data) return [];
  const items: Card[] = data.items.map((it) => ({
    type: "item",
    id: it.id,
    kind: it.kind,
    title: it.title,
    blurb: it.blurb ?? it.why,
    pill: `${KIND_LABELS[it.kind] ?? it.kind}${it.when ? ` · ${it.when}` : ""}`,
    item: it,
  }));
  const briefs: Card[] = (data.briefings ?? []).map((b) => ({ type: "brief", id: b.id, kind: b.kind, title: b.title, blurb: b.blurb, pill: `${BRIEF_LABEL[b.kind] ?? "Briefing"} · ${b.pill}`, brief: b }));
  return [...items, ...briefs];
}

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

/** The immersive "Needs you" home: a carousel of album-style cards with a week strip and a dock. */
export default function NeedsHome({
  onNavigate,
  onAsk,
  onCount,
  preview,
  initialIdx = 0,
  initialOpen = false,
}: {
  onNavigate: (v: DockView) => void;
  onAsk: (prompt: string) => void;
  onCount?: (n: number) => void;
  /** Static data for the dev preview page (skips the server). */
  preview?: NeedsYou;
  initialIdx?: number;
  initialOpen?: boolean;
}) {
  const [data, setData] = useState<NeedsYou | null>(preview ?? null);
  const [error, setError] = useState<string | null>(null);
  const [idx, setIdx] = useState(initialIdx);
  const [open, setOpen] = useState(initialOpen);
  const pollsLeft = useRef(4);
  const drag = useRef<number | null>(null);
  const now = useClock();

  const refresh = useCallback(() => {
    if (preview) return;
    getNeedsYou()
      .then((d) => {
        setData(d);
        setError(null);
        onCount?.(d.items.length);
        setIdx((i) => Math.min(i, Math.max(0, d.items.length + (d.briefings?.length ?? 0) - 1)));
        // the local model writes the "why now" lines in the background: look again shortly
        if (d.blurbs_pending && pollsLeft.current > 0) {
          pollsLeft.current -= 1;
          window.setTimeout(refresh, 7000);
        }
      })
      .catch((e) => setError(String(e instanceof Error ? e.message : e)));
  }, [onCount, preview]);

  useEffect(() => {
    refresh();
    const t = window.setInterval(() => {
      pollsLeft.current = 2;
      refresh();
    }, 5 * 60 * 1000);
    return () => window.clearInterval(t);
  }, [refresh]);

  const cards = buildCards(data);
  const items = cards;
  const go = useCallback((delta: number) => setIdx((i) => Math.max(0, Math.min(items.length - 1, i + delta))), [items.length]);

  useEffect(() => {
    const onKey = (e: KeyboardEvent) => {
      if ((e.target as HTMLElement)?.tagName === "INPUT") return;
      if (e.key === "ArrowRight") go(1);
      else if (e.key === "ArrowLeft") go(-1);
      else if (e.key === "Escape") setOpen(false);
      else if (e.key === "Enter" && items.length) setOpen(true);
    };
    window.addEventListener("keydown", onKey);
    return () => window.removeEventListener("keydown", onKey);
  }, [go, items.length]);

  const days = data ? weekDays(data.date) : [];
  const current = cards[idx];
  const time = now.toLocaleTimeString([], { hour: "numeric", minute: "2-digit" });
  const dateLabel = now.toLocaleDateString([], { weekday: "long", month: "long", day: "numeric" });

  return (
    <div className="loki-home">
      <header className="loki-home-top">
        <div className="loki-home-brand">
          <img src="/loki.svg" alt="" width={22} height={22} />
          <span>Loki</span>
          <span className="loki-home-sep">/</span>
          <b>Home</b>
        </div>
        <button type="button" className="loki-home-listbtn" onClick={() => onNavigate("needslist")} title="Show as a plain list"><Icon name="list" /> List</button>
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
        <button type="button" className="loki-home-needs" onClick={() => onNavigate("needs")} title="Refresh">
          <b>Needs you</b>
          <small>{data?.items.length ?? 0} item{data?.items.length === 1 ? "" : "s"}</small>
        </button>
      </div>

      {data?.state.note && <p className="loki-home-note">{data.state.note}</p>}
      {data?.focus.current && <p className="loki-home-note">Now {data.focus.current.start}–{data.focus.current.end}: {data.focus.current.what}</p>}
      {error && <p className="loki-home-err">{error}</p>}

      <div
        className="loki-home-stage"
        onPointerDown={(e) => (drag.current = e.clientX)}
        onPointerUp={(e) => {
          if (drag.current !== null && Math.abs(e.clientX - drag.current) > 50) go(e.clientX < drag.current ? 1 : -1);
          drag.current = null;
        }}
      >
        {data && items.length === 0 && (
          <div className="loki-home-card loki-home-card-center" style={{ backgroundImage: artUrl(data.date, "sprint") }}>
            <div className="loki-home-shade" />
            <div className="loki-home-copy">
              <small>All clear</small>
              <h2>Nothing needs you right now</h2>
            </div>
          </div>
        )}
        {items.map((it, i) => {
          const o = i - idx;
          if (Math.abs(o) > 2) return null;
          return (
            <div
              key={it.id}
              className={`loki-home-card ${o === 0 ? "loki-home-card-center" : ""}`}
              style={{
                backgroundImage: artUrl(it.id, it.kind),
                transform: `translateX(${o * 64}%) scale(${1 - Math.abs(o) * 0.1})`,
                opacity: o === 0 ? 1 : Math.abs(o) === 1 ? 0.5 : 0.2,
                zIndex: 10 - Math.abs(o),
              }}
              onClick={() => (o === 0 ? setOpen(true) : setIdx(i))}
              role="button"
              tabIndex={o === 0 ? 0 : -1}
              aria-label={it.title}
            >
              <div className="loki-home-shade" />
              <span className="loki-home-pill">{it.pill}</span>
              <div className="loki-home-copy">
                <small>{it.blurb}</small>
                <h2>{it.title}</h2>
              </div>
              {o === 0 && <span className="loki-home-open">Open →</span>}
            </div>
          );
        })}
        {items.length > 1 && (
          <>
            <button type="button" className="loki-home-arrow loki-home-prev" onClick={() => go(-1)} disabled={idx === 0} aria-label="Previous">‹</button>
            <button type="button" className="loki-home-arrow loki-home-next" onClick={() => go(1)} disabled={idx === items.length - 1} aria-label="Next">›</button>
          </>
        )}
      </div>

      {items.length > 1 && (
        <div className="loki-home-dots">
          {items.map((it, i) => (
            <button type="button" key={it.id} className={i === idx ? "on" : ""} onClick={() => setIdx(i)} aria-label={`Item ${i + 1}`} />
          ))}
        </div>
      )}

      {data && (data.hidden_by_capacity > 0 || data.snoozed > 0) && (
        <p className="loki-home-foot">
          {data.hidden_by_capacity > 0 && `${data.hidden_by_capacity} more held back to keep today light. `}
          {data.snoozed > 0 && `${data.snoozed} set aside or deferred.`}
        </p>
      )}

      <nav className="loki-home-dock" aria-label="Loki">
        {(
          [
            ["needs", "home", "Home"],
            ["chat", "chat", "Chat"],
            ["reports", "reports", "Reports"],
            ["lessons", "lessons", "Lessons"],
            ["settings", "settings", "Settings"],
          ] as [DockView, keyof typeof ICONS, string][]
        ).map(([view, icon, label]) => (
          <button type="button" key={view} className={view === "needs" ? "on" : ""} onClick={() => onNavigate(view)} title={label} aria-label={label}>
            <Icon name={icon} />
          </button>
        ))}
      </nav>

      {open && current && (
        <div className="loki-home-sheet-wrap" onClick={() => setOpen(false)}>
          <div className="loki-home-sheet" onClick={(e) => e.stopPropagation()} role="dialog" aria-label={current.title}>
            <div className="loki-home-sheet-art" style={{ backgroundImage: artUrl(current.id, current.kind) }}>
              <div className="loki-home-shade" />
              <span className="loki-home-pill">{current.pill}</span>
              <h2>{current.title}</h2>
              <button type="button" className="loki-home-close" onClick={() => setOpen(false)} aria-label="Close">✕</button>
            </div>
            {current.type === "item" ? (
              <ActionPanel
                item={current.item}
                onDone={() => {
                  setOpen(false);
                  pollsLeft.current = 2;
                  refresh();
                }}
                onAsk={(p) => {
                  setOpen(false);
                  onAsk(p);
                }}
              />
            ) : (
              <div className="loki-ny-panel">
                {current.brief.rows.map((r, i) => (
                  <div className="loki-home-row" key={i}>
                    <b>{r.link ? <a href={r.link} target="_blank" rel="noreferrer">{r.head} ↗</a> : r.head}</b>
                    {r.text && <span>{r.text}</span>}
                  </div>
                ))}
                {current.brief.link && (
                  <p className="loki-ny-source">
                    <a href={current.brief.link} target="_blank" rel="noreferrer">Open {current.brief.link.replace(/^https?:\/\//, "").replace(/\/$/, "")} ↗</a>
                    {" · "}
                    {current.brief.source_path}
                  </p>
                )}
                {!current.brief.link && <p className="loki-ny-source">{current.brief.source_path}</p>}
              </div>
            )}
          </div>
        </div>
      )}
    </div>
  );
}
