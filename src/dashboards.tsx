import { useMemo, useState, type ReactNode } from "react";
import { BarList, Kpis, Pills, type Opt } from "./dash";
import { navigate } from "./router";
import type { Briefing } from "./transport";

// ---------- shared bits ----------
const TYPE_COLOR: [string, string][] = [["school", "#3987e5"], ["research", "#3987e5"], ["admin", "#8c98a2"], ["home", "#d55181"], ["family", "#d55181"], ["project", "#199e70"], ["fitness", "#2f9e4a"], ["physical", "#2f9e4a"], ["personal", "#c98500"]];
const typeColor = (t: string) => TYPE_COLOR.find(([k]) => t.toLowerCase().includes(k))?.[1] ?? "#9085e9";
const fmt = (m: number) => `${String(Math.floor(m / 60)).padStart(2, "0")}${String(m % 60).padStart(2, "0")}`;
const href = (u: string) => ({ href: u, target: u.startsWith("http") ? "_blank" : undefined, rel: "noreferrer noopener" });
const Link = ({ url, children }: { url?: string | null; children: ReactNode }) => (url ? <a {...href(url)}>{children}</a> : <>{children}</>);

function Shell({ b, children, onAsk }: { b: Briefing; children: ReactNode; onAsk?: (p: string) => void }) {
  return (
    <div className="loki-page mx">
      <div className="loki-page-head">
        <h2>{b.title}</h2>
        <div className="mx-head-actions">
          {b.note && <a className="loki-chipbtn" {...href(b.note)}>Open the note ↗</a>}
          {onAsk && <button type="button" className="loki-chipbtn" onClick={() => onAsk(`Here is the "${b.title}" card: ${b.blurb}. ${b.rows.map((r) => `${r.head}: ${r.text}`).join(" | ")}. Using only this, what stands out and what should I do first? Do not search anything.`)}>Ask Loki about this</button>}
          <button type="button" className="loki-chipbtn" onClick={() => navigate("/")}>Home</button>
        </div>
      </div>
      <p className="loki-home-note">{b.blurb}</p>
      {children}
    </div>
  );
}

const Check = ({ done }: { done: boolean }) => <span className={`db-check ${done ? "on" : ""}`} aria-label={done ? "Done" : "Open"}>{done ? "✓" : ""}</span>;
const Progress = ({ done, total, color }: { done: number; total: number; color?: string }) => (
  <span className="db-prog"><span style={{ width: `${total ? (done / total) * 100 : 0}%`, background: color ?? "var(--good)" }} /></span>
);

// ---------- Today ----------
type TWin = { start: number; end: number; type: string; what: string; link?: string | null; current: boolean };
type TItem = { text: string; done: boolean; mit?: number | null; link?: string | null };
type TData = { now_min: number; windows: TWin[]; mits: { n: number; text: string; state: string }[]; sections: { name: string; done: number; total: number; items: TItem[] }[]; state: string; done: number; total: number };

function Today({ b, onAsk }: { b: Briefing; onAsk: (p: string) => void }) {
  const d = b.data as TData;
  const lo = Math.min(420, ...d.windows.map((w) => w.start - 20)), hi = Math.max(1320, ...d.windows.map((w) => w.end + 20));
  const pos = (m: number) => `${((m - lo) / (hi - lo)) * 100}%`;
  const cur = d.windows.find((w) => w.current);
  const next = d.windows.find((w) => w.start > d.now_min);
  const mitsDone = d.mits.filter((m) => m.state === "done").length;
  return (
    <Shell b={b} onAsk={onAsk}>
      <Kpis items={[
        { n: cur ? cur.what.slice(0, 22) : next ? `${fmt(next.start)}` : "Done", label: cur ? "Now" : next ? `Next: ${next.what.slice(0, 26)}` : "Blocks finished" },
        { n: `${d.windows.filter((w) => w.end <= d.now_min).length}/${d.windows.length}`, label: "Blocks done" },
        { n: `${mitsDone}/${d.mits.length}`, label: "MITs done" },
        { n: `${d.done}/${d.total}`, label: "Tasks done" },
        { n: d.state || "—", label: "Starting state" },
      ]} />
      <section className="mx-card">
        <h3>Today's shape</h3>
        <div className="db-timeline" role="img" aria-label="Today's schedule">
          {[...Array(Math.floor((hi - lo) / 120) + 1)].map((_, i) => { const m = Math.ceil(lo / 120) * 120 + i * 120; return m <= hi ? <span key={m} className="db-tick" style={{ left: pos(m) }}>{fmt(m)}</span> : null; })}
          {d.windows.map((w, i) => (
            <div key={i} className={`db-block ${w.current ? "now" : ""} ${w.end <= d.now_min ? "past" : ""}`} style={{ left: pos(w.start), width: `calc(${pos(w.end)} - ${pos(w.start)} - 2px)`, background: typeColor(w.type) }} title={`${fmt(w.start)}–${fmt(w.end)} ${w.type}: ${w.what}`}>
              {w.end - w.start >= 60 && <Link url={w.link}>{w.what}</Link>}
            </div>
          ))}
          {d.now_min >= lo && d.now_min <= hi && <div className="db-now" style={{ left: pos(d.now_min) }} />}
        </div>
        <div className="db-legend">{Array.from(new Set(d.windows.map((w) => w.type))).map((t) => <span key={t}><i style={{ background: typeColor(t) }} />{t}</span>)}</div>
        <div className="db-list">
          {d.windows.map((w, i) => (
            <div key={i} className={`db-line ${w.current ? "now" : ""} ${w.end <= d.now_min ? "past" : ""}`} style={{ ["--c" as string]: typeColor(w.type) }}>
              <b>{fmt(w.start)}–{fmt(w.end)}</b><span className="mx-chip">{w.type}</span><Link url={w.link}>{w.what}</Link>{w.current && <em> ◀ now</em>}
            </div>
          ))}
        </div>
      </section>
      <div className="mx-charts" style={{ marginTop: 14 }}>
        <section className="mx-card">
          <h3>Today's 3</h3>
          <div className="db-mits">
            {d.mits.map((m) => (
              <div key={m.n} className={`db-mit ${m.state}`}>
                <b>{m.n}</b><span>{m.text}</span><em>{m.state === "done" ? "Done" : m.state === "open" ? "In progress" : "Not tracked"}</em>
              </div>
            ))}
          </div>
        </section>
        {d.sections.map((s) => (
          <section className="mx-card" key={s.name}>
            <h3>{s.name} <small>{s.done}/{s.total}</small></h3>
            <Progress done={s.done} total={s.total} />
            <div className="db-items">
              {s.items.map((it, i) => <div key={i} className={`db-item ${it.done ? "done" : ""}`}><Check done={it.done} /><Link url={it.link}>{it.text}</Link>{it.mit ? <span className="mx-chip q">MIT {it.mit}</span> : null}</div>)}
            </div>
          </section>
        ))}
      </div>
    </Shell>
  );
}

// ---------- Sprint ----------
type SData = {
  week: string; days_left: number | null; goal: string; priorities: string[];
  capacity: { available: number | null; committed: number | null; buffer: number | null; buffer_pct: number | null };
  wip: { active: number; max: number; done: number } | null;
  active: { text: string; done: boolean; link?: string | null }[];
  domains: { name: string; done: number; total: number; items: TItem[] }[];
  events: { day: string; text: string }[]; queue: number; done: string[];
};

function Sprint({ b, onAsk }: { b: Briefing; onAsk: (p: string) => void }) {
  const d = b.data as SData;
  const cap = d.capacity;
  const avail = cap.available ?? 0, com = cap.committed ?? 0;
  const pct = cap.buffer_pct ?? (avail ? Math.round(((avail - com) / avail) * 100) : null);
  const total = d.domains.reduce((n, x) => n + x.total, 0), done = d.domains.reduce((n, x) => n + x.done, 0);
  return (
    <Shell b={b} onAsk={onAsk}>
      <Kpis items={[
        { n: d.days_left ?? "—", label: "Days left" },
        { n: d.wip ? `${d.wip.active}/${d.wip.max}` : "—", label: "Active (WIP)" },
        { n: d.wip?.done ?? done, label: "Done" },
        { n: pct !== null ? `${pct}%` : "—", label: "Buffer", tone: pct !== null && pct < 20 ? "bad" : "" },
        { n: d.queue, label: "In the queue" },
      ]} />
      <div className="mx-charts">
        <section className="mx-card">
          <h3>Goal</h3>
          <p className="db-goal">{d.goal}</p>
          {d.priorities.length > 0 && <ol className="db-prio">{d.priorities.map((p, i) => <li key={i}>{p}</li>)}</ol>}
        </section>
        <section className="mx-card">
          <h3>Capacity</h3>
          {avail > 0 ? (
            <>
              <div className="db-cap" role="img" aria-label="Capacity">
                <span className="used" style={{ flexGrow: com }}>{com}h committed</span>
                <span className="free" style={{ flexGrow: Math.max(0, avail - com) }}>{Math.max(0, +(avail - com).toFixed(1))}h buffer</span>
              </div>
              <p className="mx-meta">{avail}h available. Target: keep at least 20% as buffer.</p>
            </>
          ) : <p className="mx-meta">No capacity numbers in the note yet.</p>}
          {d.wip && (
            <div className="db-slots" aria-label="Work in progress">
              {[...Array(d.wip.max)].map((_, i) => <span key={i} className={i < d.wip!.active ? "on" : ""} />)}
              <em>{d.wip.active} of {d.wip.max} active slots</em>
            </div>
          )}
        </section>
        <section className="mx-card">
          <h3>Progress by area <small>{done}/{total}</small></h3>
          {d.domains.map((x) => (
            <div key={x.name} className="db-dom"><span>{x.name}</span><Progress done={x.done} total={x.total} color={typeColor(x.name)} /><em>{x.done}/{x.total}</em></div>
          ))}
        </section>
      </div>
      {d.active.length > 0 && (
        <section className="mx-card" style={{ marginTop: 14 }}>
          <h3>Active this sprint</h3>
          <div className="db-items">{d.active.map((a, i) => <div key={i} className={`db-item ${a.done ? "done" : ""}`}><Check done={a.done} /><Link url={a.link}>{a.text}</Link></div>)}</div>
        </section>
      )}
      <div className="mx-charts" style={{ marginTop: 14 }}>
        {d.domains.map((x) => (
          <section className="mx-card" key={x.name} style={{ borderTop: `3px solid ${typeColor(x.name)}` }}>
            <h3>{x.name}</h3>
            <div className="db-items">{x.items.map((it, i) => <div key={i} className={`db-item ${it.done ? "done" : ""}`}><Check done={it.done} /><Link url={it.link}>{it.text}</Link></div>)}</div>
          </section>
        ))}
      </div>
      {d.events.length > 0 && (
        <section className="mx-card" style={{ marginTop: 14 }}>
          <h3>Events this week</h3>
          <div className="db-week">{d.events.map((e, i) => <div key={i} className="db-day"><b>{e.day}</b><span>{e.text}</span></div>)}</div>
        </section>
      )}
      {d.done.length > 0 && (
        <section className="mx-card" style={{ marginTop: 14 }}>
          <h3>Done</h3>
          <div className="db-items">{d.done.map((x, i) => <div key={i} className="db-item done"><Check done />{x}</div>)}</div>
        </section>
      )}
    </Shell>
  );
}

// ---------- Backlog ----------
type BItem = { area: string; name: string; estimate: string; next_action: string; unlock: string; sprint: string; link: string };
const AREA_COLOR: Record<string, string> = { Tech: "#199e70", Home: "#d55181", School: "#3987e5", Self: "#c98500" };
const hours = (e: string) => {
  const h = e.match(/(\d+(?:\.\d+)?)\s*h/i), m = e.match(/(\d+)\s*m/i);
  return (h ? parseFloat(h[1]) : 0) + (m ? parseInt(m[1], 10) / 60 : 0);
};

function Backlog({ b, onAsk }: { b: Briefing; onAsk: (p: string) => void }) {
  const items = (b.data as { items: BItem[] }).items;
  const [area, setArea] = useState<Set<string>>(new Set());
  const [sprint, setSprint] = useState<Set<string>>(new Set());
  const [has, setHas] = useState<Set<string>>(new Set());
  const [q, setQ] = useState("");
  const flip = (set: Set<string>, setter: (s: Set<string>) => void) => (k: string) => { const n = new Set(set); n.has(k) ? n.delete(k) : n.add(k); setter(n); };
  const hasOf = (i: BItem) => [...(i.next_action ? ["next"] : ["no_next"]), ...(i.estimate ? ["est"] : ["no_est"]), ...(i.unlock ? ["unlock"] : [])];
  const pass = (i: BItem, skip?: string) =>
    (skip === "area" || area.size === 0 || area.has(i.area)) &&
    (skip === "sprint" || sprint.size === 0 || sprint.has(i.sprint || "none")) &&
    (skip === "has" || has.size === 0 || [...has].every((h) => hasOf(i).includes(h))) &&
    (!q || `${i.name} ${i.next_action} ${i.unlock}`.toLowerCase().includes(q.toLowerCase()));
  const shown = useMemo(() => items.filter((i) => pass(i)), [items, area, sprint, has, q]); // eslint-disable-line react-hooks/exhaustive-deps
  const areas = Array.from(new Set(items.map((i) => i.area))).sort();
  const opt = (k: string, label: string, test: (i: BItem) => boolean, skip: string, color?: string): Opt => ({ key: k, label, n: items.filter((i) => pass(i, skip) && test(i)).length, color });
  const totalH = shown.reduce((n, i) => n + hours(i.estimate), 0);
  return (
    <Shell b={b} onAsk={onAsk}>
      <Kpis items={[
        { n: items.length, label: "Backlog items", onClick: () => { setArea(new Set()); setSprint(new Set()); setHas(new Set()); setQ(""); } },
        { n: items.filter((i) => i.sprint === "active").length, label: "Active this sprint", onClick: () => setSprint(new Set(["active"])) },
        { n: items.filter((i) => i.sprint === "queue").length, label: "Queued", onClick: () => setSprint(new Set(["queue"])) },
        { n: items.filter((i) => !i.next_action).length, label: "Without a next action", tone: "warn", onClick: () => setHas(new Set(["no_next"])) },
        { n: `${Math.round(totalH * 10) / 10}h`, label: "Estimated (shown)" },
      ]} />
      <div className="mx-charts">
        <section className="mx-card"><h3>By area</h3><BarList opts={areas.map((a) => opt(a, a, (i) => i.area === a, "area", AREA_COLOR[a]))} active={area} onToggle={flip(area, setArea)} /></section>
        <section className="mx-card"><h3>Sprint status</h3><BarList opts={[opt("active", "Active", (i) => i.sprint === "active", "sprint", "#e6a04b"), opt("queue", "Queued", (i) => i.sprint === "queue", "sprint", "#6f8fb0"), opt("none", "Not in the sprint", (i) => !i.sprint, "sprint", "#6a757d")]} active={sprint} onToggle={flip(sprint, setSprint)} /></section>
      </div>
      <div className="mx-slicers">
        <div className="mx-slicers-head"><h3>Filter</h3><input className="nw-search" style={{ maxWidth: 280 }} type="search" placeholder="Search items…" value={q} onChange={(e) => setQ(e.target.value)} /></div>
        <Pills title="Area" opts={areas.map((a) => opt(a, a, (i) => i.area === a, "area", AREA_COLOR[a]))} active={area} onToggle={flip(area, setArea)} />
        <Pills title="Sprint" opts={[opt("active", "Active", (i) => i.sprint === "active", "sprint"), opt("queue", "Queued", (i) => i.sprint === "queue", "sprint"), opt("none", "Not in sprint", (i) => !i.sprint, "sprint")]} active={sprint} onToggle={flip(sprint, setSprint)} />
        <Pills title="Has" opts={[opt("next", "Next action", (i) => !!i.next_action, "has"), opt("no_next", "No next action", (i) => !i.next_action, "has"), opt("est", "Estimate", (i) => !!i.estimate, "has"), opt("unlock", "Unlocks something", (i) => !!i.unlock, "has")]} active={has} onToggle={flip(has, setHas)} />
      </div>
      <p className="mx-toolbar">{shown.length} of {items.length} items</p>
      <div className="db-cards">
        {shown.map((i) => (
          <article key={`${i.area}/${i.name}`} className="db-card" style={{ ["--c" as string]: AREA_COLOR[i.area] ?? "#9085e9" }}>
            <h4><a {...href(i.link)}>{i.name}</a></h4>
            <div className="mx-tags">
              <span className="mx-chip cat" style={{ ["--cat" as string]: AREA_COLOR[i.area] }}><i />{i.area}</span>
              {i.estimate && <span className="mx-chip">{i.estimate}</span>}
              {i.sprint === "active" && <span className="mx-chip urg urg-priority">◆ Active</span>}
              {i.sprint === "queue" && <span className="mx-chip">Queued</span>}
            </div>
            {i.next_action ? <p><b>Start:</b> {i.next_action}</p> : <p className="mx-meta">No next action yet.</p>}
            {i.unlock && <p className="mx-meta">Unlocks: {i.unlock}</p>}
          </article>
        ))}
      </div>
    </Shell>
  );
}

// ---------- Countdowns ----------
type CEv = { date: string; days: number; text: string; topic: string; link?: string | null };
const TOPIC_COLOR: Record<string, string> = { school: "#3987e5", fitness: "#2f9e4a", home: "#d55181", other: "#9085e9" };
const TOPIC_LABEL: Record<string, string> = { school: "School", fitness: "Fitness", home: "Home and family", other: "Other" };

function Countdowns({ b, onAsk }: { b: Briefing; onAsk: (p: string) => void }) {
  const events = (b.data as { events: CEv[] }).events;
  const [topics, setTopics] = useState<Set<string>>(new Set());
  const shown = events.filter((e) => topics.size === 0 || topics.has(e.topic));
  const max = Math.max(30, ...events.map((e) => e.days));
  const opts: Opt[] = Object.keys(TOPIC_LABEL).map((k) => ({ key: k, label: TOPIC_LABEL[k], n: events.filter((e) => e.topic === k).length, color: TOPIC_COLOR[k] }));
  const flip = (k: string) => setTopics((s) => { const n = new Set(s); n.has(k) ? n.delete(k) : n.add(k); return n; });
  const next = events.find((e) => e.days >= 0);
  const months = Array.from(new Set(shown.map((e) => e.date.slice(0, 7))));
  const when = (n: number) => (n === 0 ? "Today" : n === 1 ? "Tomorrow" : `${n} days`);
  return (
    <Shell b={b} onAsk={onAsk}>
      <Kpis items={[
        { n: next ? when(next.days) : "—", label: next ? `Next: ${next.text.slice(0, 34)}` : "Nothing ahead" },
        { n: events.filter((e) => e.days <= 7).length, label: "In the next 7 days", tone: "warn" },
        { n: events.filter((e) => e.days <= 30).length, label: "In the next 30 days" },
        { n: events.length, label: "In the next 60 days" },
      ]} />
      <section className="mx-card">
        <h3>The next {max} days</h3>
        <div className="db-line-track" role="img" aria-label="Events along the next days">
          {[0, 7, 14, 21, 28, 35, 42, 49, 56].filter((d) => d <= max).map((d) => <span key={d} className="db-tick" style={{ left: `${(d / max) * 100}%` }}>{d === 0 ? "today" : `+${d}d`}</span>)}
          {shown.map((e, i) => <a key={i} className="db-dot" style={{ left: `${(e.days / max) * 100}%`, background: TOPIC_COLOR[e.topic], top: `${22 + (i % 3) * 14}px` }} title={`${e.date} · ${e.text}`} {...(e.link ? href(e.link) : {})} />)}
        </div>
        <div className="mx-slicers" style={{ border: 0, padding: "8px 0 0", background: "none" }}>
          <Pills title="Topic" opts={opts} active={topics} onToggle={flip} />
        </div>
      </section>
      {months.map((m) => (
        <section key={m} style={{ marginTop: 14 }}>
          <h3 className="db-month">{new Date(`${m}-01T12:00:00`).toLocaleDateString([], { month: "long", year: "numeric" })}</h3>
          <div className="db-cards">
            {shown.filter((e) => e.date.startsWith(m)).map((e, i) => (
              <article key={i} className={`db-card db-cd ${e.days <= 3 ? "hot" : e.days <= 7 ? "warm" : ""}`} style={{ ["--c" as string]: TOPIC_COLOR[e.topic] }}>
                <div className="db-days"><b className={e.days === 0 ? "today" : ""}>{e.days === 0 ? "Today" : e.days}</b>{e.days > 0 && <span>{e.days === 1 ? "day" : "days"}</span>}</div>
                <div>
                  <p className="mx-meta">{new Date(`${e.date}T12:00:00`).toLocaleDateString([], { weekday: "short", month: "short", day: "numeric" })}</p>
                  <p><Link url={e.link}>{e.text}</Link></p>
                  <span className="mx-chip cat" style={{ ["--cat" as string]: TOPIC_COLOR[e.topic] }}><i />{TOPIC_LABEL[e.topic]}</span>
                </div>
              </article>
            ))}
          </div>
        </section>
      ))}
    </Shell>
  );
}

/** The dashboard for a briefing, when the server sent structured data for it. */
export function dashboardFor(b: Briefing, onAsk: (p: string) => void): ReactNode | null {
  if (!b.data) return null;
  switch (b.kind) {
    case "shape": return <Today b={b} onAsk={onAsk} />;
    case "week": return <Sprint b={b} onAsk={onAsk} />;
    case "backlog": return <Backlog b={b} onAsk={onAsk} />;
    case "countdowns": return <Countdowns b={b} onAsk={onAsk} />;
    default: return null;
  }
}
