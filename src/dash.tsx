// Small building blocks shared by the dashboard tabs (Mail, News, …). Styles: `.mx-*` in App.css.
import * as React from "react";
export type Kpi = { n: number | string; label: string; tone?: "warn" | "bad" | ""; onClick?: () => void };

/** Headline numbers as one line of text (UI rule 3: a row of tiles competes with the page's
 *  one job). Zero counts are left out unless every count is zero; each number still filters. */
export function Kpis({ items }: { items: Kpi[] }) {
  const shown = items.some((k) => k.n !== 0 && k.n !== "0") ? items.filter((k, i) => i === 0 || (k.n !== 0 && k.n !== "0")) : items.slice(0, 1);
  return (
    <p className="mx-summary">
      {shown.map((k) => (
        <button type="button" key={k.label} className={k.tone ? `t-${k.tone}` : ""} onClick={k.onClick} disabled={!k.onClick}><b>{k.n}</b> {k.label}</button>
      ))}
    </p>
  );
}

export type Opt = { key: string; label: string; n: number; color?: string };

/** Clickable horizontal bars: one per option, filtering when clicked. */
export function BarList({ opts, active, onToggle }: { opts: Opt[]; active: Set<string>; onToggle: (key: string) => void }) {
  const max = Math.max(1, ...opts.map((o) => o.n));
  return (
    <div className="mx-bars">
      {opts.map((o) => (
        <button type="button" key={o.key} className={`mx-bar ${active.has(o.key) ? "on" : ""} ${o.n === 0 ? "zero" : ""}`} onClick={() => onToggle(o.key)} title={`Filter to ${o.label}`}>
          <span className="mx-bar-label"><i style={{ background: o.color ?? "var(--accent)" }} />{o.label}</span>
          <span className="mx-bar-track"><span style={{ width: `${(o.n / max) * 100}%`, background: o.color ?? "var(--accent)" }} /></span>
          <span className="mx-bar-n">{o.n}</span>
        </button>
      ))}
    </div>
  );
}

/** One slicer row: a title and toggle pills with live counts. */
export function Pills({ title, opts, active, onToggle }: { title: string; opts: Opt[]; active: Set<string>; onToggle: (key: string) => void }) {
  return (
    <div className="mx-slicer">
      <span className="mx-slicer-title">{title}</span>
      {opts.map((o) => (
        <button type="button" key={o.key} className={`mx-pill ${active.has(o.key) ? "on" : ""}`} onClick={() => onToggle(o.key)} disabled={o.n === 0 && !active.has(o.key)}>
          {o.color && <i style={{ background: o.color }} />}
          {o.label} <em>{o.n}</em>
        </button>
      ))}
    </div>
  );
}

/** A fold for the secondary parts of a page (UI rules 2, 3, 9: about four blocks on first view, summary first, density
 *  opt-in). Remembers whether you left it open, per page. */
export function Details({ id, label = "Details and filters", children }: { id: string; label?: string; children: React.ReactNode }) {
  const key = `loki.details.${id}`;
  const [open, setOpen] = React.useState(() => {
    try {
      return localStorage.getItem(key) === "1";
    } catch {
      return false;
    }
  });
  return (
    <details className="mx-details" open={open} onToggle={(e) => {
      const o = (e.currentTarget as HTMLDetailsElement).open;
      setOpen(o);
      try { localStorage.setItem(key, o ? "1" : "0"); } catch { /* private window */ }
    }}>
      <summary>{label}</summary>
      {open && children}
    </details>
  );
}

/** One line of clickable counts that says what matters, in place of a row of KPI tiles. */
export function Summary({ items }: { items: { n: number | string; label: string; on?: boolean; onClick?: () => void }[] }) {
  return (
    <p className="mx-summary">
      {items.map((it) => (
        <button type="button" key={it.label} className={it.on ? "on" : ""} onClick={it.onClick} disabled={!it.onClick}><b>{it.n}</b> {it.label}</button>
      ))}
    </p>
  );
}
