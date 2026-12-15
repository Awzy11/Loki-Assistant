import { useMemo, useState } from "react";

/** Calendar date picker for daily outputs (a family member's idea, 12/13): a month grid instead of a long row of date bubbles.
 *  Tap a day to show just that day. In Range mode, tap a first and a last day to show every day between. Days that have
 *  an output are marked with how many items they hold; days without one can't be picked. */

export type DayCount = { date: string; count?: number };

const pad = (n: number) => String(n).padStart(2, "0");
const iso = (d: Date) => `${d.getFullYear()}-${pad(d.getMonth() + 1)}-${pad(d.getDate())}`;
const parse = (s: string) => new Date(`${s}T12:00:00`);
const nice = (s: string) => parse(s).toLocaleDateString([], { month: "short", day: "numeric" });

export default function DatePicker({ days, selected, onChange }: { days: DayCount[]; selected: Set<string>; onChange: (next: Set<string>) => void }) {
  const have = useMemo(() => new Map(days.map((d) => [d.date, d.count ?? 0])), [days]);
  const sorted = useMemo(() => [...have.keys()].sort(), [have]);
  const latest = sorted[sorted.length - 1] ?? iso(new Date());
  const [month, setMonth] = useState(() => {
    const first = [...selected].sort().pop() ?? latest;
    const d = parse(first);
    return new Date(d.getFullYear(), d.getMonth(), 1);
  });
  const [range, setRange] = useState(false);
  const [anchor, setAnchor] = useState<string | null>(null);

  const cells = useMemo(() => {
    const start = new Date(month);
    start.setDate(1 - ((start.getDay() + 6) % 7)); // Monday first
    return Array.from({ length: 42 }, (_, i) => {
      const d = new Date(start);
      d.setDate(start.getDate() + i);
      return { iso: iso(d), day: d.getDate(), inMonth: d.getMonth() === month.getMonth() };
    }).filter((_, i, all) => i < 35 || all.slice(35).some((x) => x.inMonth));
  }, [month]);

  const between = (a: string, b: string) => {
    const [lo, hi] = a < b ? [a, b] : [b, a];
    return new Set(sorted.filter((d) => d >= lo && d <= hi));
  };
  const pick = (d: string) => {
    if (!have.has(d)) return;
    if (!range) return onChange(new Set([d]));
    if (!anchor) {
      setAnchor(d);
      onChange(new Set([d]));
    } else {
      onChange(between(anchor, d));
      setAnchor(null);
    }
  };
  const lastN = (n: number) => {
    const from = parse(latest);
    from.setDate(from.getDate() - (n - 1));
    onChange(between(iso(from), latest));
    setAnchor(null);
  };
  const shift = (by: number) => setMonth((m) => new Date(m.getFullYear(), m.getMonth() + by, 1));
  const sel = [...selected].sort();
  const summary = !sel.length ? "No days picked" : sel.length === 1 ? nice(sel[0]) : `${nice(sel[0])} – ${nice(sel[sel.length - 1])} (${sel.length} days)`;
  const firstMonth = sorted[0] ? parse(sorted[0]) : month;
  const lastMonth = parse(latest);

  return (
    <div className="dp">
      <div className="dp-head">
        <button type="button" className="dp-nav" aria-label="Previous month" onClick={() => shift(-1)} disabled={month <= new Date(firstMonth.getFullYear(), firstMonth.getMonth(), 1)}>‹</button>
        <b>{month.toLocaleDateString([], { month: "long", year: "numeric" })}</b>
        <button type="button" className="dp-nav" aria-label="Next month" onClick={() => shift(1)} disabled={month >= new Date(lastMonth.getFullYear(), lastMonth.getMonth(), 1)}>›</button>
      </div>
      <div className="dp-modes" role="group" aria-label="Pick">
        <button type="button" className={!range ? "on" : ""} aria-pressed={!range} onClick={() => { setRange(false); setAnchor(null); }}>One day</button>
        <button type="button" className={range ? "on" : ""} aria-pressed={range} onClick={() => { setRange(true); setAnchor(null); }}>Range</button>
        <button type="button" onClick={() => { onChange(new Set([latest])); setAnchor(null); }}>Latest</button>
        <button type="button" onClick={() => lastN(7)}>Last 7 days</button>
      </div>
      <div className="dp-grid" role="grid" aria-label="Days">
        {["M", "T", "W", "T", "F", "S", "S"].map((w, i) => <span key={i} className="dp-wd" aria-hidden="true">{w}</span>)}
        {cells.map((c) => {
          const n = have.get(c.iso);
          const on = selected.has(c.iso);
          return (
            <button
              type="button"
              key={c.iso}
              className={`dp-day${c.inMonth ? "" : " out"}${n !== undefined ? " has" : ""}${on ? " on" : ""}${anchor === c.iso ? " anchor" : ""}`}
              disabled={n === undefined}
              aria-pressed={on}
              aria-label={`${nice(c.iso)}${n !== undefined ? `, ${n} items` : ", nothing"}`}
              onClick={() => pick(c.iso)}
            >
              <span>{c.day}</span>
              {n !== undefined && <em>{n}</em>}
            </button>
          );
        })}
      </div>
      <p className="dp-sum">{range && anchor ? `From ${nice(anchor)} — now tap the last day.` : summary}</p>
    </div>
  );
}
