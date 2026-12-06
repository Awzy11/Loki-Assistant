import { useMemo, useState, type ReactNode } from "react";

/** Generative UI: the model writes a fenced ```loki-ui block holding one JSON object, and the
 * chat draws it with one of a fixed set of components. Anything that doesn't parse or match a
 * known shape falls back to the raw block, so a bad block never breaks a reply. */

type Cell = string | number | boolean | null;

export interface TableSpec {
  type: "table";
  title?: string;
  columns: string[];
  rows: Cell[][];
}
export interface ChartSpec {
  type: "chart";
  kind?: "bar" | "line";
  title?: string;
  labels: string[];
  series: { name: string; values: number[] }[];
  unit?: string;
}
export interface CardsSpec {
  type: "cards";
  title?: string;
  items: { title: string; subtitle?: string; badge?: string; fields?: Record<string, Cell>; body?: string }[];
}
export type UiSpec = TableSpec | ChartSpec | CardsSpec;

const isStr = (v: unknown): v is string => typeof v === "string";
const isNum = (v: unknown): v is number => typeof v === "number" && Number.isFinite(v);
const isCell = (v: unknown) => v === null || ["string", "number", "boolean"].includes(typeof v);

/** Parse and validate a block. Returns an error string instead of throwing. */
export function parseUiSpec(raw: string): UiSpec | string {
  let v: unknown;
  try {
    v = JSON.parse(raw);
  } catch (e) {
    return `not valid JSON (${(e as Error).message})`;
  }
  if (!v || typeof v !== "object") return "expected a JSON object";
  const o = { ...(v as Record<string, unknown>) };
  // Small models often write {"type":"line"} for {"type":"chart","kind":"line"}; accept it.
  if (o.type === "bar" || o.type === "line") {
    o.kind = o.type;
    o.type = "chart";
  }
  if (o.title !== undefined && !isStr(o.title)) return "title must be a string";
  switch (o.type) {
    case "table": {
      if (!Array.isArray(o.columns) || !o.columns.every(isStr)) return "table.columns must be a list of strings";
      if (!Array.isArray(o.rows) || !o.rows.every((r) => Array.isArray(r) && r.every(isCell)))
        return "table.rows must be a list of lists of plain values";
      return o as unknown as TableSpec;
    }
    case "chart": {
      if (o.kind !== undefined && o.kind !== "bar" && o.kind !== "line") return 'chart.kind must be "bar" or "line"';
      if (!Array.isArray(o.labels) || !o.labels.every(isStr)) return "chart.labels must be a list of strings";
      const n = o.labels.length;
      if (
        !Array.isArray(o.series) ||
        o.series.length === 0 ||
        !o.series.every(
          (s) => s && isStr(s.name) && Array.isArray(s.values) && s.values.length === n && s.values.every(isNum),
        )
      )
        return "chart.series must be [{name, values}] with one number per label";
      return o as unknown as ChartSpec;
    }
    case "cards": {
      if (!Array.isArray(o.items) || !o.items.every((i) => i && isStr(i.title))) return "cards.items must each have a title";
      return o as unknown as CardsSpec;
    }
    default:
      return `unknown type ${JSON.stringify(o.type)} (use table, chart or cards)`;
  }
}

function fmt(c: Cell): string {
  if (c === null) return "—";
  if (typeof c === "number") return c.toLocaleString();
  return String(c);
}

function compare(a: Cell, b: Cell): number {
  if (typeof a === "number" && typeof b === "number") return a - b;
  if (a === null) return 1;
  if (b === null) return -1;
  return String(a).localeCompare(String(b), undefined, { numeric: true });
}

function UiTable({ spec }: { spec: TableSpec }) {
  const [sort, setSort] = useState<{ col: number; dir: 1 | -1 } | null>(null);
  const [filter, setFilter] = useState("");
  const rows = useMemo(() => {
    const q = filter.trim().toLowerCase();
    let r = q ? spec.rows.filter((row) => row.some((c) => fmt(c).toLowerCase().includes(q))) : spec.rows.slice();
    if (sort) r = r.sort((a, b) => compare(a[sort.col] ?? null, b[sort.col] ?? null) * sort.dir);
    return r;
  }, [spec.rows, sort, filter]);
  const clickHead = (i: number) =>
    setSort((s) => (s?.col !== i ? { col: i, dir: 1 } : s.dir === 1 ? { col: i, dir: -1 } : null));
  return (
    <>
      {spec.rows.length > 5 && (
        <input
          className="loki-ui-filter"
          type="search"
          placeholder={`Filter ${spec.rows.length} rows…`}
          value={filter}
          onChange={(e) => setFilter(e.target.value)}
        />
      )}
      <div className="loki-ui-scroll">
        <table className="loki-ui-table">
          <thead>
            <tr>
              {spec.columns.map((c, i) => (
                <th key={i} aria-sort={sort?.col === i ? (sort.dir === 1 ? "ascending" : "descending") : "none"}>
                  <button type="button" onClick={() => clickHead(i)}>
                    {c}
                    <span className="loki-ui-sort">{sort?.col === i ? (sort.dir === 1 ? " ▲" : " ▼") : ""}</span>
                  </button>
                </th>
              ))}
            </tr>
          </thead>
          <tbody>
            {rows.map((row, ri) => (
              <tr key={ri}>
                {spec.columns.map((_, ci) => (
                  <td key={ci} className={typeof row[ci] === "number" ? "num" : undefined}>
                    {fmt(row[ci] ?? null)}
                  </td>
                ))}
              </tr>
            ))}
          </tbody>
        </table>
      </div>
      {filter && <div className="loki-ui-note">{rows.length} of {spec.rows.length} rows</div>}
    </>
  );
}

const SERIES_COLORS = ["var(--loki-ui-c1)", "var(--loki-ui-c2)", "var(--loki-ui-c3)", "var(--loki-ui-c4)"];

function niceMax(v: number): number {
  if (v <= 0) return 1;
  const p = 10 ** Math.floor(Math.log10(v));
  const m = v / p;
  return (m <= 1 ? 1 : m <= 2 ? 2 : m <= 5 ? 5 : 10) * p;
}

function UiChart({ spec }: { spec: ChartSpec }) {
  const [hover, setHover] = useState<number | null>(null);
  const kind = spec.kind ?? "bar";
  const all = spec.series.flatMap((s) => s.values);
  // Bars start at zero; lines zoom to the data so small changes (body weight) stay visible.
  let lo: number, hi: number;
  if (kind === "bar") {
    lo = Math.min(0, ...all);
    hi = niceMax(Math.max(...all, 0));
  } else {
    const mn = Math.min(...all), mx = Math.max(...all);
    const pad = (mx - mn || Math.abs(mx) || 1) * 0.15;
    const step = niceMax((mx - mn + 2 * pad) / 4);
    lo = Math.floor((mn - pad) / step) * step;
    hi = Math.ceil((mx + pad) / step) * step;
  }
  const W = 560, H = 220, L = 44, R = 8, T = 10, B = 34;
  const pw = W - L - R, ph = H - T - B;
  const n = spec.labels.length;
  const band = pw / Math.max(n, 1);
  const y = (v: number) => T + ph - ((v - lo) / (hi - lo || 1)) * ph;
  // Gridlines at round steps so labels never read as rounded-off values.
  const tickStep = niceMax((hi - lo) / 5);
  const ticks: number[] = [];
  for (let t = Math.ceil(lo / tickStep) * tickStep; t <= hi + tickStep * 1e-9; t += tickStep) ticks.push(t);
  const ns = spec.series.length;
  const bw = Math.max(2, (band * 0.7) / ns);
  const labelEvery = Math.ceil(n / 10);
  return (
    <>
      <svg className="loki-ui-chart" viewBox={`0 0 ${W} ${H}`} role="img" aria-label={spec.title ?? "chart"}>
        {ticks.map((t, i) => (
          <g key={i}>
            <line x1={L} x2={W - R} y1={y(t)} y2={y(t)} className="grid" />
            <text x={L - 6} y={y(t) + 4} textAnchor="end" className="axis">
              {Number(t.toFixed(6)).toLocaleString()}
            </text>
          </g>
        ))}
        {spec.labels.map((lab, i) =>
          i % labelEvery === 0 ? (
            <text key={i} x={L + band * (i + 0.5)} y={H - B + 16} textAnchor="middle" className="axis">
              {lab.length > 10 ? lab.slice(0, 9) + "…" : lab}
            </text>
          ) : null,
        )}
        {kind === "bar"
          ? spec.series.map((s, si) =>
              s.values.map((v, i) => (
                <rect
                  key={`${si}-${i}`}
                  x={L + band * i + band * 0.15 + bw * si}
                  y={Math.min(y(v), y(0))}
                  width={bw}
                  height={Math.abs(y(0) - y(v))}
                  fill={SERIES_COLORS[si % SERIES_COLORS.length]}
                  opacity={hover === null || hover === i ? 1 : 0.45}
                />
              )),
            )
          : spec.series.map((s, si) => (
              <g key={si}>
                <polyline
                  fill="none"
                  stroke={SERIES_COLORS[si % SERIES_COLORS.length]}
                  strokeWidth={2}
                  points={s.values.map((v, i) => `${L + band * (i + 0.5)},${y(v)}`).join(" ")}
                />
                {s.values.map((v, i) => (
                  <circle key={i} cx={L + band * (i + 0.5)} cy={y(v)} r={hover === i ? 4 : 2.5}
                    fill={SERIES_COLORS[si % SERIES_COLORS.length]} />
                ))}
              </g>
            ))}
        {spec.labels.map((_, i) => (
          <rect key={`hit${i}`} x={L + band * i} y={T} width={band} height={ph} fill="transparent"
            onMouseEnter={() => setHover(i)} onMouseLeave={() => setHover(null)} onClick={() => setHover(i)} />
        ))}
      </svg>
      <div className="loki-ui-legend">
        {hover !== null ? (
          <span>
            <b>{spec.labels[hover]}</b>
            {spec.series.map((s, si) => (
              <span key={si}>
                {" · "}
                <i style={{ background: SERIES_COLORS[si % SERIES_COLORS.length] }} />
                {ns > 1 ? `${s.name}: ` : ""}
                {s.values[hover].toLocaleString()}
                {spec.unit ? ` ${spec.unit}` : ""}
              </span>
            ))}
          </span>
        ) : (
          spec.series.map((s, si) => (
            <span key={si}>
              <i style={{ background: SERIES_COLORS[si % SERIES_COLORS.length] }} />
              {s.name}
              {spec.unit ? ` (${spec.unit})` : ""}
            </span>
          ))
        )}
      </div>
    </>
  );
}

function UiCards({ spec }: { spec: CardsSpec }) {
  return (
    <div className="loki-ui-cards">
      {spec.items.map((it, i) => (
        <div key={i} className="loki-ui-card">
          <div className="loki-ui-card-head">
            <span className="loki-ui-card-title">{it.title}</span>
            {it.badge && <span className="loki-ui-badge">{it.badge}</span>}
          </div>
          {it.subtitle && <div className="loki-ui-card-sub">{it.subtitle}</div>}
          {it.fields && (
            <dl>
              {Object.entries(it.fields).map(([k, v]) => (
                <div key={k}>
                  <dt>{k}</dt>
                  <dd>{fmt(v)}</dd>
                </div>
              ))}
            </dl>
          )}
          {it.body && <p>{it.body}</p>}
        </div>
      ))}
    </div>
  );
}

export function UiBlock({ raw }: { raw: string }) {
  const [showSource, setShowSource] = useState(false);
  const spec = useMemo(() => parseUiSpec(raw), [raw]);
  if (typeof spec === "string") {
    // An unfinished block while the reply is still streaming in.
    if (spec.startsWith("not valid JSON") && !raw.trim().endsWith("}")) {
      return <div className="loki-ui loki-ui-pending"><span className="loki-spinner" /> Drawing view…</div>;
    }
    return (
      <div className="loki-ui loki-ui-bad">
        <div className="loki-ui-note">Couldn't draw this view: {spec}</div>
        <pre>{raw}</pre>
      </div>
    );
  }
  let body: ReactNode;
  if (spec.type === "table") body = <UiTable spec={spec} />;
  else if (spec.type === "chart") body = <UiChart spec={spec} />;
  else body = <UiCards spec={spec} />;
  return (
    <div className={`loki-ui loki-ui-kind-${spec.type}`}>
      <div className="loki-ui-head">
        {spec.title && <span className="loki-ui-title">{spec.title}</span>}
        <button type="button" className="loki-ui-src" onClick={() => setShowSource((s) => !s)}>
          {showSource ? "view" : "data"}
        </button>
      </div>
      {showSource ? <pre>{raw}</pre> : body}
    </div>
  );
}

/** The fenced-code language that marks a generative-UI block. */
export const UI_LANG = "loki-ui";
