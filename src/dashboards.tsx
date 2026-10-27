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

// ---------- charts ----------
function LineChart({ points, labels, color, unit, avg, wide, height = 130 }: { points: (number | null)[]; labels: string[]; color: string; unit?: string; avg?: boolean; wide?: boolean; height?: number }) {
  const vals = points.filter((p): p is number => p !== null);
  if (vals.length < 2) return <p className="mx-meta">Not enough readings yet.</p>;
  const W = wide ? 660 : 340, L = 34, R = 8, T = 12, B = 22;
  const lo = Math.min(...vals), hi = Math.max(...vals), pad = (hi - lo || 1) * 0.15;
  const y0 = lo - pad, y1 = hi + pad;
  const x = (i: number) => L + (i / (points.length - 1)) * (W - L - R);
  const y = (v: number) => T + (1 - (v - y0) / (y1 - y0)) * (height - T - B);
  const mean = vals.reduce((a, b) => a + b, 0) / vals.length;
  let d = "", pen = false;
  points.forEach((p, i) => { if (p === null) { pen = false; return; } d += `${pen ? "L" : "M"}${x(i).toFixed(1)} ${y(p).toFixed(1)} `; pen = true; });
  const fmtv = (v: number) => (Number.isInteger(v) ? String(v) : v.toFixed(1));
  const last = points.map((p) => p !== null).lastIndexOf(true);
  return (
    <svg className="db-chart" viewBox={`0 0 ${W} ${height}`} role="img" aria-label={`Line chart, ${fmtv(lo)} to ${fmtv(hi)} ${unit ?? ""}`}>
      {[lo, (lo + hi) / 2, hi].map((v, i) => <g key={i}><line x1={L} x2={W - R} y1={y(v)} y2={y(v)} className="db-grid" /><text x={L - 6} y={y(v) + 4} textAnchor="end" className="db-axis">{fmtv(v)}</text></g>)}
      {avg && <><line x1={L} x2={W - R} y1={y(mean)} y2={y(mean)} stroke={color} strokeDasharray="4 4" opacity=".5" /><text x={W - R} y={y(mean) - 4} textAnchor="end" className="db-axis">avg {fmtv(mean)}</text></>}
      <path d={d} fill="none" stroke={color} strokeWidth="2.2" strokeLinejoin="round" strokeLinecap="round" />
      {points.map((p, i) => p !== null && <circle key={i} cx={x(i)} cy={y(p)} r={i === last ? 4 : 2.6} fill={color} stroke="var(--bg1, #0f2630)" strokeWidth="1.5"><title>{`${labels[i]}: ${fmtv(p)} ${unit ?? ""}`}</title></circle>)}
      {[0, Math.floor((points.length - 1) / 2), points.length - 1].map((i) => <text key={i} x={x(i)} y={height - 5} textAnchor={i === 0 ? "start" : i === points.length - 1 ? "end" : "middle"} className="db-axis">{labels[i]}</text>)}
    </svg>
  );
}

const when = (iso: string) => new Date(iso);
const dayLabel = (iso: string) => when(`${iso.slice(0, 10)}T12:00:00`).toLocaleDateString([], { weekday: "short", month: "short", day: "numeric" });

// ---------- Workflows ----------
type WF = { id: string; name: string; active: boolean; link: string; schedule?: string | null; last_status?: string | null; last_ago?: string | null; next?: string | null; runs: number };
type WData = { workflows: WF[]; by_day: { back: number; ok: number; failed: number }[]; recent: { workflow: string; status: string; ago: string }[]; failing: number };
const wfState = (w: WF) => (!w.last_status ? "warn" : w.last_status === "success" ? "ok" : "fail");

function Workflows({ b, onAsk }: { b: Briefing; onAsk: (p: string) => void }) {
  const d = b.data as WData;
  const active = d.workflows.filter((w) => w.active), inactive = d.workflows.filter((w) => !w.active);
  const total = d.by_day.reduce((n, x) => n + x.ok + x.failed, 0);
  const max = Math.max(1, ...d.by_day.map((x) => x.ok + x.failed));
  return (
    <Shell b={b} onAsk={onAsk}>
      <Kpis items={[
        { n: `${active.length}/${d.workflows.length}`, label: "Workflows active" },
        { n: d.failing, label: "Failing", tone: d.failing ? "bad" : "" },
        { n: total, label: "Runs in 7 days" },
        { n: active.filter((w) => w.last_status).length, label: "Have run recently" },
      ]} />
      <div className="mx-charts">
        <section className="mx-card">
          <h3>Runs per day</h3>
          <div className="db-cols" role="img" aria-label="Runs per day, successes and failures">
            {d.by_day.map((x) => (
              <div key={x.back} className="db-col" title={`${x.ok} ok, ${x.failed} failed`}>
                <div className="db-colbar" style={{ height: `${((x.ok + x.failed) / max) * 100}%` }}>
                  {x.failed > 0 && <span style={{ flexGrow: x.failed, background: "var(--bad)" }} />}
                  {x.ok > 0 && <span style={{ flexGrow: x.ok, background: "var(--good)" }} />}
                </div>
                <small>{x.back === 0 ? "today" : `-${x.back}d`}</small><em>{x.ok + x.failed}</em>
              </div>
            ))}
          </div>
        </section>
        <section className="mx-card">
          <h3>Latest runs</h3>
          <div className="db-items">{d.recent.length === 0 && <p className="mx-meta">No runs recorded.</p>}{d.recent.map((r, i) => <div key={i} className="db-item"><span className={`loki-dot loki-dot-${r.status === "success" ? "ok" : "fail"}`} aria-hidden="true" /><span>{r.workflow}</span><em className="db-dim">{r.status} · {r.ago}</em></div>)}</div>
        </section>
      </div>
      <h3 className="db-month" style={{ marginTop: 14 }}>Active workflows</h3>
      <div className="db-cards">
        {active.map((w) => (
          <article key={w.id} className="db-card" style={{ ["--c" as string]: wfState(w) === "ok" ? "var(--good)" : wfState(w) === "fail" ? "var(--bad)" : "var(--warn)" }}>
            <h4><span className={`loki-dot loki-dot-${wfState(w)}`} aria-hidden="true" /> <a {...href(w.link)}>{w.name}</a></h4>
            <div className="mx-tags">{w.schedule && <span className="mx-chip">{w.schedule}</span>}<span className="mx-chip">{wfState(w) === "ok" ? "Last run OK" : wfState(w) === "fail" ? `Last run ${w.last_status}` : "No runs yet"}</span></div>
            <p className="mx-meta">{w.last_ago ? `Last run ${w.last_ago}` : "Never run in the records n8n returned"}{w.next ? ` · next ${w.next}` : ""}{w.runs > 1 ? ` · ${w.runs} recent runs` : ""}</p>
          </article>
        ))}
      </div>
      {inactive.length > 0 && (
        <section className="mx-card" style={{ marginTop: 14 }}>
          <h3>Inactive <small>{inactive.length}</small></h3>
          <div className="mx-tags">{inactive.map((w) => <a key={w.id} className="mx-chip" {...href(w.link)}>{w.name}</a>)}</div>
        </section>
      )}
    </Shell>
  );
}

// ---------- Leads ----------
type LData = { hire: number; fix: number; items: { title: string; detail: string; link?: string | null }[]; stats?: { total: number; by_kind: Record<string, number>; by_status: Record<string, number>; by_source: { source: string; n: number; hire: number; fix: number }[]; per_day: { d: string; n: number; hire: number }[] } | null };
const STATUS_COLOR: Record<string, string> = { new: "#6f8fb0", interested: "#e6a04b", replied: "#2f9e4a", passed: "#6a757d" };

function Leads({ b, onAsk }: { b: Briefing; onAsk: (p: string) => void }) {
  const d = b.data as LData;
  const st = d.stats;
  const noop = new Set<string>();
  const none = () => {};
  const days = (st?.per_day ?? []).slice(-30);
  const dmax = Math.max(1, ...days.map((x) => x.n));
  return (
    <Shell b={b} onAsk={onAsk}>
      <Kpis items={[
        { n: d.hire, label: "Hire-me today", tone: d.hire ? "warn" : "" },
        { n: d.fix, label: "Fix-it today" },
        { n: st?.total ?? "—", label: "Leads tracked" },
        { n: (st?.by_status.interested ?? 0) + (st?.by_status.replied ?? 0), label: "In conversation" },
        { n: st?.by_status.new ?? "—", label: "Not yet looked at" },
      ]} />
      {st && (
        <div className="mx-charts">
          <section className="mx-card"><h3>Pipeline</h3><BarList opts={Object.entries(st.by_status).map(([k, n]) => ({ key: k, label: k[0].toUpperCase() + k.slice(1), n, color: STATUS_COLOR[k] ?? "#9085e9" }))} active={noop} onToggle={none} /></section>
          <section className="mx-card"><h3>By platform</h3><BarList opts={st.by_source.slice(0, 8).map((s) => ({ key: s.source, label: `${s.source} · ${s.hire} hire`, n: s.n, color: "#3987e5" }))} active={noop} onToggle={none} /></section>
          <section className="mx-card">
            <h3>Posts per day <small>last {days.length}</small></h3>
            <div className="db-cols tight" role="img" aria-label="Leads per day">
              {days.map((x) => <div key={x.d} className="db-col" title={`${x.d}: ${x.n} posts, ${x.hire} hire-me`}><div className="db-colbar" style={{ height: `${(x.n / dmax) * 100}%` }}><span style={{ flexGrow: x.hire, background: "var(--accent)" }} /><span style={{ flexGrow: x.n - x.hire, background: "#6f8fb0" }} /></div></div>)}
            </div>
            <div className="db-legend"><span><i style={{ background: "var(--accent)" }} />Hire-me</span><span><i style={{ background: "#6f8fb0" }} />Other</span></div>
          </section>
        </div>
      )}
      <h3 className="db-month" style={{ marginTop: 14 }}>Today's ranked hire-me leads</h3>
      <div className="db-cards">
        {d.items.length === 0 && <p className="loki-home-note">No hire-me leads in today's scan.</p>}
        {d.items.map((it, i) => (
          <article key={i} className="db-card" style={{ ["--c" as string]: "var(--accent)" }}>
            <h4>{i + 1}. {it.title}</h4>
            <p>{it.detail}</p>
            {it.link && <a className="loki-chipbtn" {...href(it.link)}>Open the post ↗</a>}
          </article>
        ))}
      </div>
      {b.link && <p style={{ marginTop: 14 }}><a className="loki-chipbtn" {...href(b.link)}>Open the full leads dashboard ↗</a></p>}
    </Shell>
  );
}

// ---------- Network & security ----------
type NData = { issues: number; tiles: { label: string; value: string; sub: string; state: string }[]; devices: { name: string; online: boolean; state: string }[] };

function Network({ b, onAsk }: { b: Briefing; onAsk: (p: string) => void }) {
  const d = b.data as NData;
  const online = d.devices.filter((x) => x.online).length;
  return (
    <Shell b={b} onAsk={onAsk}>
      <Kpis items={[
        { n: d.issues === 0 ? "All quiet" : d.issues, label: d.issues === 0 ? "Nothing to look at" : "Things to look at", tone: d.issues ? "bad" : "" },
        { n: `${online}/${d.devices.length}`, label: "Tailnet devices reachable", tone: online < d.devices.length ? "warn" : "" },
      ]} />
      <div className="db-cards" style={{ marginTop: 4 }}>
        {d.tiles.map((t) => (
          <article key={t.label} className="db-card" style={{ ["--c" as string]: t.state === "ok" ? "var(--good)" : t.state === "warn" ? "var(--warn)" : "#6f8fb0" }}>
            <p className="mx-meta">{t.label}</p>
            <div className="db-big">{t.value}</div>
            <div className="mx-tags"><span className={`mx-chip ${t.state === "warn" ? "slip" : ""}`}>{t.state === "ok" ? "✓ OK" : t.state === "warn" ? "▲ Check it" : "● Info"}</span></div>
            {t.sub && <p className="mx-meta">{t.sub}</p>}
          </article>
        ))}
      </div>
      <section className="mx-card" style={{ marginTop: 14 }}>
        <h3>Devices on the tailnet</h3>
        <div className="db-cards" style={{ gridTemplateColumns: "repeat(auto-fill, minmax(190px, 1fr))" }}>
          {d.devices.map((x) => <div key={x.name} className="db-dev"><span className={`loki-dot loki-dot-${x.online ? "ok" : "fail"}`} aria-hidden="true" /><b>{x.name}</b><em>{x.online ? x.state : "offline"}</em></div>)}
        </div>
      </section>
      {b.link && <p style={{ marginTop: 14 }}><a className="loki-chipbtn" {...href(b.link)}>Open monitoring ↗</a></p>}
    </Shell>
  );
}

// ---------- Weather ----------
type WxData = { now: { temp: number; feels: number; wind: number; cond: string }; hourly: { time: string; temp: number; pop: number; cond: string }[]; daily: { date: string; hi: number; lo: number; pop: number; cond: string; sunrise: string; sunset: string }[]; place: string };

function Weather({ b, onAsk }: { b: Briefing; onAsk: (p: string) => void }) {
  const d = b.data as WxData;
  const t0 = d.daily[0];
  const hl = d.hourly.map((h) => when(h.time).toLocaleTimeString([], { hour: "numeric" }));
  const clock = (iso: string) => when(iso).toLocaleTimeString([], { hour: "numeric", minute: "2-digit" });
  return (
    <Shell b={b} onAsk={onAsk}>
      <div className="mx-charts">
        <section className="mx-card db-hero">
          <p className="mx-meta">{d.place}</p>
          <div className="db-bigtemp">{Math.round(d.now.temp)}°</div>
          <p>{d.now.cond} · feels like {Math.round(d.now.feels)}° · wind {Math.round(d.now.wind)} mph</p>
          {t0 && <p className="mx-meta">High {Math.round(t0.hi)}° · low {Math.round(t0.lo)}° · rain {t0.pop}% · sunrise {clock(t0.sunrise)} · sunset {clock(t0.sunset)}</p>}
        </section>
        <section className="mx-card" style={{ gridColumn: "span 2" }}>
          <h3>Next 36 hours: temperature (°F)</h3>
          <LineChart wide points={d.hourly.map((h) => Math.round(h.temp))} labels={hl} color="var(--accent)" unit="°F" />
          <h3 style={{ marginTop: 10 }}>Chance of rain</h3>
          <div className="db-cols tight" style={{ height: 56 }} role="img" aria-label="Chance of rain by hour">
            {d.hourly.map((h, i) => <div key={i} className="db-col" title={`${hl[i]}: ${h.pop}% ${h.cond}`}><div className="db-colbar" style={{ height: `${Math.max(2, h.pop)}%` }}><span style={{ background: "#3987e5" }} /></div></div>)}
          </div>
        </section>
      </div>
      <div className="db-cards" style={{ marginTop: 14 }}>
        {d.daily.map((x) => (
          <article key={x.date} className="db-card" style={{ ["--c" as string]: "#3987e5" }}>
            <h4>{dayLabel(x.date)}</h4>
            <div className="db-big">{Math.round(x.hi)}° <small>/ {Math.round(x.lo)}°</small></div>
            <p>{x.cond}</p><p className="mx-meta">Rain {x.pop}%</p>
          </article>
        ))}
      </div>
    </Shell>
  );
}

// ---------- Rhythm ----------
type RDay = { date: string; sleep: number | null; weight: number | null; waist: number | null; starting: string; depletion: string; masking: string; mits: number | null };
const STATE_COLOR: Record<string, string> = { fresh: "#2f9e4a", partial: "#e6a04b", depleted: "#e66767", low: "#2f9e4a", med: "#e6a04b", high: "#e66767" };
const avgOf = (v: (number | null)[]) => { const x = v.filter((n): n is number => n !== null); return x.length ? x.reduce((a, b) => a + b, 0) / x.length : null; };

function Strip({ title, days, field }: { title: string; days: RDay[]; field: "starting" | "depletion" | "masking" }) {
  return (
    <div className="db-strip-row">
      <span>{title}</span>
      <div className="db-strip">{days.map((d) => { const v = (d[field] || "").toLowerCase(); return <i key={d.date} style={{ background: STATE_COLOR[v] ?? "var(--field)" }} title={`${dayLabel(d.date)}: ${d[field] || "not recorded"}`}>{v ? v[0].toUpperCase() : ""}</i>; })}</div>
    </div>
  );
}

function Rhythm({ b, onAsk }: { b: Briefing; onAsk: (p: string) => void }) {
  const days = (b.data as { days: RDay[] }).days;
  const labels = days.map((d) => when(`${d.date}T12:00:00`).toLocaleDateString([], { month: "short", day: "numeric" }));
  const sleep = avgOf(days.map((d) => d.sleep)), mits = avgOf(days.map((d) => d.mits).filter((m) => m !== null && m > 0));
  const weights = days.map((d) => d.weight).filter((w): w is number => w !== null);
  const count = (f: "starting", v: string) => days.filter((d) => d[f].toLowerCase() === v).length;
  const mmax = Math.max(3, ...days.map((d) => d.mits ?? 0));
  return (
    <Shell b={b} onAsk={onAsk}>
      <Kpis items={[
        { n: sleep !== null ? `${sleep.toFixed(1)} h` : "—", label: "Average sleep" },
        { n: weights.length > 1 ? `${(weights[weights.length - 1] - weights[0]).toFixed(1)} lbs` : "—", label: "Weight change" },
        { n: `${count("starting", "fresh")}/${count("starting", "partial")}/${count("starting", "depleted")}`, label: "Fresh / Partial / Depleted" },
        { n: mits !== null ? mits.toFixed(1) : "—", label: "MITs on days with any" },
      ]} />
      <div className="mx-charts">
        <section className="mx-card"><h3>Sleep (hours)</h3><LineChart points={days.map((d) => d.sleep)} labels={labels} color="#3987e5" unit="h" avg /></section>
        <section className="mx-card"><h3>Weight (lbs)</h3><LineChart points={days.map((d) => d.weight)} labels={labels} color="#d55181" unit="lbs" /></section>
        <section className="mx-card"><h3>Waist (in)</h3><LineChart points={days.map((d) => d.waist)} labels={labels} color="#c98500" unit="in" /></section>
        <section className="mx-card">
          <h3>MITs done</h3>
          <div className="db-cols" style={{ height: 90 }} role="img" aria-label="MITs done per day">
            {days.map((d, i) => <div key={d.date} className="db-col" title={`${labels[i]}: ${d.mits ?? "not recorded"}`}><div className="db-colbar" style={{ height: `${((d.mits ?? 0) / mmax) * 100}%` }}><span style={{ background: "var(--good)" }} /></div><em>{d.mits ?? ""}</em></div>)}
          </div>
        </section>
      </div>
      <section className="mx-card" style={{ marginTop: 14 }}>
        <h3>How the days felt <small>{labels[0]} to {labels[labels.length - 1]}</small></h3>
        <Strip title="Starting state" days={days} field="starting" />
        <Strip title="Depletion" days={days} field="depletion" />
        <Strip title="Masking cost" days={days} field="masking" />
        <div className="db-legend"><span><i style={{ background: STATE_COLOR.fresh }} />Fresh / Low</span><span><i style={{ background: STATE_COLOR.partial }} />Partial / Med</span><span><i style={{ background: STATE_COLOR.depleted }} />Depleted / High</span><span><i style={{ background: "var(--field)", border: "1px solid var(--line-2)" }} />Not recorded</span></div>
      </section>
    </Shell>
  );
}

// ---------- Signals ----------
type SigItem = { title: string; text: string; link?: string | null; domain: string };

function Signals({ b, onAsk }: { b: Briefing; onAsk: (p: string) => void }) {
  const items = (b.data as { items: SigItem[] }).items;
  const [dom, setDom] = useState<Set<string>>(new Set());
  const domains = Array.from(new Set(items.map((i) => i.domain || "no link")));
  const opts: Opt[] = domains.map((d) => ({ key: d, label: d, n: items.filter((i) => (i.domain || "no link") === d).length, color: "#3987e5" }));
  const flip = (k: string) => setDom((s) => { const n = new Set(s); n.has(k) ? n.delete(k) : n.add(k); return n; });
  const shown = items.filter((i) => dom.size === 0 || dom.has(i.domain || "no link"));
  return (
    <Shell b={b} onAsk={onAsk}>
      <Kpis items={[{ n: items.length, label: "Signals today", onClick: () => setDom(new Set()) }, { n: domains.length, label: "Sources" }, { n: items.filter((i) => i.link).length, label: "With a source link" }]} />
      {domains.length > 1 && <section className="mx-card"><h3>By source</h3><BarList opts={opts} active={dom} onToggle={flip} /></section>}
      <div className="db-cards" style={{ marginTop: 14 }}>
        {shown.map((i, k) => (
          <article key={k} className="db-card" style={{ ["--c" as string]: "#3987e5" }}>
            <h4>{i.title}</h4>
            <p>{i.text}</p>
            <div className="mx-tags">{i.domain && <span className="mx-chip">{i.domain}</span>}{i.link && <a className="loki-chipbtn" {...href(i.link)}>Read the source ↗</a>}</div>
          </article>
        ))}
      </div>
    </Shell>
  );
}

// ---------- Saved ----------
type SavedItem = { name: string; folder: string; at?: number | null; link: string };
const FOLDER_COLOR = ["#9085e9", "#199e70", "#d55181", "#c98500", "#3987e5", "#2f9e4a"];

function Saved({ b, onAsk }: { b: Briefing; onAsk: (p: string) => void }) {
  const d = b.data as { items: SavedItem[]; inbox_all: number; inbox_old: number };
  const [folder, setFolder] = useState<Set<string>>(new Set());
  const folders = Array.from(new Set(d.items.map((i) => i.folder || "Sources")));
  const col = (f: string) => FOLDER_COLOR[folders.indexOf(f) % FOLDER_COLOR.length];
  const opts: Opt[] = folders.map((f) => ({ key: f, label: f, n: d.items.filter((i) => (i.folder || "Sources") === f).length, color: col(f) }));
  const flip = (k: string) => setFolder((s) => { const n = new Set(s); n.has(k) ? n.delete(k) : n.add(k); return n; });
  const shown = d.items.filter((i) => folder.size === 0 || folder.has(i.folder || "Sources"));
  const day = (t?: number | null) => (t ? new Date(t * 1000).toLocaleDateString([], { month: "short", day: "numeric" }) : "");
  return (
    <Shell b={b} onAsk={onAsk}>
      <Kpis items={[
        { n: d.items.length, label: "Saved in the last 14 days", onClick: () => setFolder(new Set()) },
        { n: d.inbox_all, label: "Waiting in the Inbox" },
        { n: d.inbox_old, label: "Inbox items over 48 hours", tone: d.inbox_old ? "warn" : "" },
      ]} />
      {d.inbox_old > 0 && <p className="mx-notice" style={{ color: "var(--warn)" }}>{d.inbox_old} inbox item{d.inbox_old === 1 ? " is" : "s are"} past the 48-hour rule. Run /inbox-triage when you have a block for it.</p>}
      {folders.length > 1 && <section className="mx-card"><h3>By section</h3><BarList opts={opts} active={folder} onToggle={flip} /></section>}
      <div className="db-cards" style={{ marginTop: 14 }}>
        {shown.map((i, k) => (
          <article key={k} className="db-card" style={{ ["--c" as string]: col(i.folder || "Sources") }}>
            <h4><a {...href(i.link)}>{i.name}</a></h4>
            <div className="mx-tags"><span className="mx-chip cat" style={{ ["--cat" as string]: col(i.folder || "Sources") }}><i />{i.folder || "Sources"}</span><span className="mx-chip">{day(i.at)}</span></div>
          </article>
        ))}
      </div>
    </Shell>
  );
}

// ---------- Zotero ----------
type ZIt = { title: string; kind: string; authors: string; added?: string | null; added_at?: number | null; link?: string | null };
const KIND_LABEL: Record<string, string> = { journalArticle: "Journal article", webpage: "Web page", book: "Book", report: "Report", conferencePaper: "Conference paper", document: "Document", thesis: "Thesis", preprint: "Preprint" };

function Zotero({ b, onAsk }: { b: Briefing; onAsk: (p: string) => void }) {
  const d = b.data as { items: ZIt[]; week: number };
  const [kind, setKind] = useState<Set<string>>(new Set());
  const kinds = Array.from(new Set(d.items.map((i) => i.kind)));
  const opts: Opt[] = kinds.map((k, n) => ({ key: k, label: KIND_LABEL[k] ?? k, n: d.items.filter((i) => i.kind === k).length, color: FOLDER_COLOR[n % FOLDER_COLOR.length] }));
  const flip = (k: string) => setKind((s) => { const n = new Set(s); n.has(k) ? n.delete(k) : n.add(k); return n; });
  const shown = d.items.filter((i) => kind.size === 0 || kind.has(i.kind));
  return (
    <Shell b={b} onAsk={onAsk}>
      <Kpis items={[{ n: d.items.length, label: "Recently added", onClick: () => setKind(new Set()) }, { n: d.week, label: "Added this week" }, { n: kinds.length, label: "Kinds of item" }]} />
      {kinds.length > 1 && <section className="mx-card"><h3>By type</h3><BarList opts={opts} active={kind} onToggle={flip} /></section>}
      <div className="db-cards" style={{ marginTop: 14 }}>
        {shown.map((i, k) => (
          <article key={k} className="db-card" style={{ ["--c" as string]: FOLDER_COLOR[kinds.indexOf(i.kind) % FOLDER_COLOR.length] }}>
            <h4>{i.link ? <a {...href(i.link)}>{i.title}</a> : i.title}</h4>
            {i.authors && <p className="mx-meta">{i.authors}</p>}
            <div className="mx-tags"><span className="mx-chip">{KIND_LABEL[i.kind] ?? i.kind}</span>{i.added && <span className="mx-chip">added {i.added}</span>}</div>
          </article>
        ))}
      </div>
    </Shell>
  );
}

// ---------- Loki ----------
type LokiData = { engine: string; model: { loaded?: boolean; name?: string; vram_gb?: number; context_k?: number } | null; mcp: { up: number; total: number; tools: number; down: string[] }; context: { window_k: number; autocompact: boolean }; staged_fixes: number; step_limits: { ordinary: number; routine: number } };

function LokiCard({ b, onAsk }: { b: Briefing; onAsk: (p: string) => void }) {
  const d = b.data as LokiData;
  const tiles: { label: string; value: string; sub: string; state: "ok" | "warn" | "info" }[] = [
    { label: "Default engine", value: d.engine, sub: "Chat uses this unless you pick another", state: "info" },
    { label: "Local model", value: d.model?.loaded ? "Loaded" : "Idle", sub: d.model?.loaded ? `${d.model.name} · ${d.model.vram_gb} GB on the GPU · ${d.model.context_k}k context` : "It loads on the next message", state: d.model?.loaded ? "ok" : "info" },
    { label: "Tools (MCP)", value: `${d.mcp.up}/${d.mcp.total}`, sub: d.mcp.down.length ? `Not connected: ${d.mcp.down.join(", ")}` : `${d.mcp.tools} tools available`, state: d.mcp.down.length ? "warn" : "ok" },
    { label: "Context window", value: `${d.context.window_k}k`, sub: `Autocompact ${d.context.autocompact ? "on" : "off"}`, state: "info" },
    { label: "Steps per turn", value: `${d.step_limits.ordinary} / ${d.step_limits.routine}`, sub: "Ordinary / routines. Change it with /steps", state: "info" },
    { label: "Waiting on you", value: String(d.staged_fixes), sub: d.staged_fixes ? "Fixes ready to review on the Improve tab" : "Nothing to review", state: d.staged_fixes ? "warn" : "ok" },
  ];
  return (
    <Shell b={b} onAsk={onAsk}>
      <div className="db-cards">
        {tiles.map((t) => (
          <article key={t.label} className="db-card" style={{ ["--c" as string]: t.state === "ok" ? "var(--good)" : t.state === "warn" ? "var(--warn)" : "#6f8fb0" }}>
            <p className="mx-meta">{t.label}</p>
            <div className="db-big">{t.value}</div>
            <p className="mx-meta">{t.sub}</p>
          </article>
        ))}
      </div>
      <p style={{ marginTop: 14 }}><button type="button" className="loki-chipbtn" onClick={() => navigate("/improve")}>Open the Improve tab →</button></p>
    </Shell>
  );
}

// ---------- Finance (figures shown only on this page; never sent to a model) ----------
type FData = { month: { spent?: number | null; budget?: number | null; income?: number | null }; networth: { net?: number | null; assets?: number | null; liabilities?: number | null }; bills: { date: string; kind: string; name: string; amount?: number | null }[]; uncalibrated: number };
const money = (v?: number | null) => (v === null || v === undefined ? "—" : `${v < 0 ? "-" : ""}$${Math.abs(Math.round(v)).toLocaleString()}`);

function Finance({ b }: { b: Briefing }) {
  const d = b.data as FData;
  const { spent = 0, budget = 0, income = 0 } = d.month;
  const used = budget ? Math.round(((spent ?? 0) / budget) * 100) : null;
  const top = Math.max(1, income ?? 0, spent ?? 0, budget ?? 0);
  const assets = d.networth.assets ?? 0, liab = Math.abs(d.networth.liabilities ?? 0);
  const daysTo = (iso: string) => Math.round((new Date(`${iso}T12:00:00`).getTime() - Date.now()) / 86_400_000);
  return (
    <Shell b={b}>
      <p className="mx-notice" style={{ color: "var(--text-dim)" }}>These figures are shown only on this page. They are never sent to any model, and Loki's assistants can't read them.</p>
      <Kpis items={[
        { n: used !== null ? `${used}%` : "—", label: "Of the month's budget used", tone: used !== null && used > 100 ? "bad" : used !== null && used > 85 ? "warn" : "" },
        { n: money(spent), label: "Spent this month" },
        { n: money(income), label: "Income this month" },
        { n: money(d.networth.net), label: "Net worth" },
        { n: d.bills.length, label: "Bills coming up" },
      ]} />
      <div className="mx-charts">
        <section className="mx-card">
          <h3>This month</h3>
          {[["Income", income ?? 0, "var(--good)"], ["Spent", spent ?? 0, "var(--urg-priority, #e6a04b)"], ...(budget ? [["Budget", budget ?? 0, "#6f8fb0"]] : [])].map(([label, v, c]) => (
            <div key={label as string} className="db-dom"><span>{label as string}</span><span className="db-prog" style={{ margin: 0 }}><span style={{ width: `${((v as number) / top) * 100}%`, background: c as string }} /></span><em>{money(v as number)}</em></div>
          ))}
          {budget ? <p className="mx-meta">{used}% of the budget is spent{used !== null && used > 100 ? ", over by " + money((spent ?? 0) - budget) : ""}.</p> : <p className="mx-meta">No budget set for this month.</p>}
        </section>
        <section className="mx-card">
          <h3>Net worth</h3>
          <div className="db-big">{money(d.networth.net)}</div>
          <div className="db-cap" role="img" aria-label="Assets and liabilities">
            <span className="free" style={{ flexGrow: assets }}>Assets {money(assets)}</span>
            {liab > 0 && <span className="used" style={{ flexGrow: liab, background: "var(--bad)" }}>Debts {money(liab)}</span>}
          </div>
        </section>
      </div>
      <section className="mx-card" style={{ marginTop: 14 }}>
        <h3>Coming up</h3>
        {d.bills.length === 0 && <p className="mx-meta">Nothing due in the next 7 days.</p>}
        <div className="db-items">
          {d.bills.map((x, i) => { const n = daysTo(x.date); return (
            <div key={i} className="db-item"><span className={`mx-chip ${n <= 2 ? "slip" : ""}`}>{n <= 0 ? "Today" : n === 1 ? "Tomorrow" : `${n} days`}</span><span>{x.name}</span><em className="db-dim">{x.kind} · {money(x.amount)}</em></div>
          ); })}
        </div>
      </section>
      {d.uncalibrated > 0 && <p className="mx-notice" style={{ color: "var(--warn)" }}>{d.uncalibrated} account{d.uncalibrated === 1 ? " has" : "s have"} no starting balance in the Ledger, so its totals may be off.</p>}
      {b.link && <p style={{ marginTop: 14 }}><a className="loki-chipbtn" {...href(b.link)}>Open the Ledger ↗</a></p>}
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
    case "workflows": return <Workflows b={b} onAsk={onAsk} />;
    case "leads": return <Leads b={b} onAsk={onAsk} />;
    case "network": return <Network b={b} onAsk={onAsk} />;
    case "weather": return <Weather b={b} onAsk={onAsk} />;
    case "rhythm": return <Rhythm b={b} onAsk={onAsk} />;
    case "signals": return <Signals b={b} onAsk={onAsk} />;
    case "saved": return <Saved b={b} onAsk={onAsk} />;
    case "zotero": return <Zotero b={b} onAsk={onAsk} />;
    case "loki": return <LokiCard b={b} onAsk={onAsk} />;
    case "finance": return <Finance b={b} />;
    default: return null;
  }
}
