import { useMemo, useState, type MouseEvent } from "react";

/** Interactive chart for ```loki-ui {"type":"chart"} blocks.
 *  - Over time: hover tooltip with the real values, click legend chips to hide/show series,
 *    and series with very different ranges each get their own scale (weight vs sleep).
 *  - Compare (2+ series): scatter of any two series, least-squares trend line, Pearson r,
 *    and a "next day" lag that pairs X on one label with Y on the following one. */

export type Num = number | null;
export interface ChartSeries {
  name: string;
  values: Num[];
  unit?: string;
}
export interface ChartSpec {
  type: "chart";
  kind?: "bar" | "line";
  title?: string;
  labels: string[];
  series: ChartSeries[];
  unit?: string;
  view?: "time" | "compare";
  x?: string;
  y?: string;
  lag?: number;
}

const COLORS = ["var(--loki-ui-c1)", "var(--loki-ui-c2)", "var(--loki-ui-c3)", "var(--loki-ui-c4)"];
const color = (i: number) => COLORS[i % COLORS.length];

export function niceStep(v: number): number {
  if (!(v > 0)) return 1;
  const p = 10 ** Math.floor(Math.log10(v));
  const m = v / p;
  return (m <= 1 ? 1 : m <= 2 ? 2 : m <= 5 ? 5 : 10) * p;
}

/** A padded, round-number range around the data (bars include zero). */
function range(vals: number[], includeZero: boolean): [number, number] {
  if (vals.length === 0) return [0, 1];
  let mn = Math.min(...vals), mx = Math.max(...vals);
  if (includeZero) {
    mn = Math.min(0, mn);
    mx = Math.max(0, mx);
    const s = niceStep((mx - mn) / 4 || 1);
    return [Math.floor(mn / s) * s, Math.ceil(mx / s) * s || s];
  }
  const pad = (mx - mn || Math.abs(mx) || 1) * 0.12;
  const s = niceStep((mx - mn + 2 * pad) / 4);
  return [Math.floor((mn - pad) / s) * s, Math.ceil((mx + pad) / s) * s];
}

function ticks(lo: number, hi: number): number[] {
  const s = niceStep((hi - lo) / 5);
  const out: number[] = [];
  for (let t = Math.ceil(lo / s) * s; t <= hi + s * 1e-9; t += s) out.push(Number(t.toFixed(6)));
  return out;
}

const fmtNum = (v: number) => Number(v.toFixed(3)).toLocaleString();
const unitOf = (spec: ChartSpec, s: ChartSeries) => s.unit ?? spec.unit ?? "";
const withUnit = (v: Num, u: string) => (v === null ? "—" : `${fmtNum(v)}${u ? ` ${u}` : ""}`);

/** Pearson correlation, least-squares fit and count over the paired, non-missing points. */
export function fit(pts: [number, number][]) {
  const n = pts.length;
  if (n < 3) return null;
  const mx = pts.reduce((a, p) => a + p[0], 0) / n;
  const my = pts.reduce((a, p) => a + p[1], 0) / n;
  let sxx = 0, syy = 0, sxy = 0;
  for (const [x, y] of pts) {
    sxx += (x - mx) ** 2;
    syy += (y - my) ** 2;
    sxy += (x - mx) * (y - my);
  }
  if (sxx === 0 || syy === 0) return null;
  const slope = sxy / sxx;
  return { n, r: sxy / Math.sqrt(sxx * syy), slope, intercept: my - slope * mx };
}

function strength(r: number) {
  const a = Math.abs(r);
  const word = a < 0.1 ? "no" : a < 0.3 ? "weak" : a < 0.5 ? "moderate" : a < 0.7 ? "fairly strong" : "strong";
  return a < 0.1 ? "no clear relationship" : `${word} ${r > 0 ? "positive" : "negative"} relationship`;
}

const W = 560, H = 240, L = 48, R = 48, T = 12, B = 34;
const PW = W - L - R, PH = H - T - B;

interface Tip { x: number; y: number; lines: { text: string; color?: string; bold?: boolean }[] }

function Tooltip({ tip }: { tip: Tip | null }) {
  if (!tip) return null;
  const left = tip.x > 0.6 ? undefined : `${tip.x * 100}%`;
  const right = tip.x > 0.6 ? `${(1 - tip.x) * 100}%` : undefined;
  return (
    <div className="loki-ui-tip" style={{ left, right, top: `${tip.y * 100}%` }}>
      {tip.lines.map((l, i) => (
        <div key={i} style={{ fontWeight: l.bold ? 600 : undefined }}>
          {l.color && <i style={{ background: l.color }} />}
          {l.text}
        </div>
      ))}
    </div>
  );
}

function TimeView({ spec, hidden, toggle }: { spec: ChartSpec; hidden: Set<number>; toggle: (i: number) => void }) {
  const [hover, setHover] = useState<number | null>(null);
  const [shared, setShared] = useState<boolean | null>(null);
  const kind = spec.kind ?? "line";
  const visible = spec.series.map((s, i) => ({ s, i })).filter(({ i }) => !hidden.has(i));
  const nums = (s: ChartSeries) => s.values.filter((v): v is number => v !== null);

  // Own scales by default when line series sit at very different magnitudes or units.
  const autoOwn = useMemo(() => {
    if (kind === "bar" || visible.length < 2) return false;
    const units = new Set(visible.map(({ s }) => unitOf(spec, s)));
    if (units.size > 1) return true;
    const spans = visible.map(({ s }) => {
      const v = nums(s);
      return Math.max(Math.abs(Math.max(...v)), Math.abs(Math.min(...v)), 1e-9);
    });
    return Math.max(...spans) / Math.min(...spans) > 3;
  }, [spec, kind, visible.map((v) => v.i).join()]);
  const own = kind === "line" && visible.length > 1 && (shared === null ? autoOwn : !shared);

  const sharedRange = range(visible.flatMap(({ s }) => nums(s)), kind === "bar");
  const ranges = spec.series.map((s) => (own ? range(nums(s), false) : sharedRange));
  const n = spec.labels.length;
  const band = PW / Math.max(n, 1);
  const cx = (i: number) => L + band * (i + 0.5);
  const yOf = (si: number, v: number) => {
    const [lo, hi] = ranges[si];
    return T + PH - ((v - lo) / (hi - lo || 1)) * PH;
  };
  const labelEvery = Math.ceil(n / 8);
  // Axis labels: shared axis, or with own scales the first two visible series (left, right).
  const leftIdx = own ? visible[0]?.i : undefined;
  const rightIdx = own ? visible[1]?.i : undefined;
  const leftTicks = ticks(...(own && leftIdx !== undefined ? ranges[leftIdx] : sharedRange));
  const rightTicks = own && rightIdx !== undefined ? ticks(...ranges[rightIdx]) : [];
  const bw = Math.max(2, (band * 0.7) / Math.max(visible.length, 1));

  const onMove = (e: MouseEvent<SVGSVGElement>) => {
    const box = e.currentTarget.getBoundingClientRect();
    const x = ((e.clientX - box.left) / box.width) * W;
    const i = Math.floor((x - L) / band);
    setHover(i >= 0 && i < n ? i : null);
  };

  const tip: Tip | null =
    hover === null
      ? null
      : {
          x: cx(hover) / W,
          y: 0.05,
          lines: [
            { text: spec.labels[hover], bold: true },
            ...visible.map(({ s, i }) => ({ text: `${s.name}: ${withUnit(s.values[hover], unitOf(spec, s))}`, color: color(i) })),
          ],
        };

  return (
    <>
      {kind === "line" && visible.length > 1 && (
        <div className="loki-ui-tools">
          <button type="button" className={own ? "on" : ""} onClick={() => setShared(own)}>
            {own ? "Own scales" : "Shared scale"}
          </button>
          {own && <span className="loki-ui-note">each line uses its own range; hover for real values</span>}
        </div>
      )}
      <div className="loki-ui-plot">
        <svg className="loki-ui-chart" viewBox={`0 0 ${W} ${H}`} role="img" aria-label={spec.title ?? "chart"}
          onMouseMove={onMove} onMouseLeave={() => setHover(null)}>
          {leftTicks.map((t) => {
            const yy = own && leftIdx !== undefined ? yOf(leftIdx, t) : T + PH - ((t - sharedRange[0]) / (sharedRange[1] - sharedRange[0] || 1)) * PH;
            return (
              <g key={`l${t}`}>
                <line x1={L} x2={W - R} y1={yy} y2={yy} className="grid" />
                <text x={L - 6} y={yy + 4} textAnchor="end" className="axis" style={own ? { fill: color(leftIdx!) } : undefined}>
                  {fmtNum(t)}
                </text>
              </g>
            );
          })}
          {rightIdx !== undefined &&
            rightTicks.map((t) => (
              <text key={`r${t}`} x={W - R + 6} y={yOf(rightIdx, t) + 4} className="axis" style={{ fill: color(rightIdx) }}>
                {fmtNum(t)}
              </text>
            ))}
          {spec.labels.map((lab, i) =>
            i % labelEvery === 0 ? (
              <text key={i} x={cx(i)} y={H - B + 16} textAnchor="middle" className="axis">
                {lab.length > 10 ? lab.slice(0, 9) + "…" : lab}
              </text>
            ) : null,
          )}
          {hover !== null && <line x1={cx(hover)} x2={cx(hover)} y1={T} y2={T + PH} className="cursor" />}
          {kind === "bar"
            ? visible.map(({ s, i: si }, vi) =>
                s.values.map((v, i) =>
                  v === null ? null : (
                    <rect key={`${si}-${i}`} x={L + band * i + band * 0.15 + bw * vi} y={Math.min(yOf(si, v), yOf(si, 0))}
                      width={bw} height={Math.abs(yOf(si, 0) - yOf(si, v))} fill={color(si)}
                      opacity={hover === null || hover === i ? 1 : 0.45} />
                  ),
                ),
              )
            : visible.map(({ s, i: si }) => {
                // Break the line at missing values instead of drawing through them.
                const segs: string[][] = [[]];
                s.values.forEach((v, i) => {
                  if (v === null) segs.push([]);
                  else segs[segs.length - 1].push(`${cx(i)},${yOf(si, v)}`);
                });
                return (
                  <g key={si}>
                    {segs.filter((g) => g.length > 1).map((g, k) => (
                      <polyline key={k} fill="none" stroke={color(si)} strokeWidth={2} points={g.join(" ")} />
                    ))}
                    {s.values.map((v, i) =>
                      v === null ? null : (
                        <circle key={i} cx={cx(i)} cy={yOf(si, v)} r={hover === i ? 4.5 : n > 40 ? 1.5 : 2.5} fill={color(si)} />
                      ),
                    )}
                  </g>
                );
              })}
        </svg>
        <Tooltip tip={tip} />
      </div>
      <Legend spec={spec} hidden={hidden} toggle={toggle} />
    </>
  );
}

function Legend({ spec, hidden, toggle }: { spec: ChartSpec; hidden: Set<number>; toggle: (i: number) => void }) {
  if (spec.series.length < 2) {
    const s = spec.series[0];
    const u = unitOf(spec, s);
    return (
      <div className="loki-ui-legend">
        <span><i style={{ background: color(0) }} />{s.name}{u ? ` (${u})` : ""}</span>
      </div>
    );
  }
  return (
    <div className="loki-ui-legend">
      {spec.series.map((s, i) => {
        const u = unitOf(spec, s);
        return (
          <button key={i} type="button" className={`loki-ui-chip${hidden.has(i) ? " off" : ""}`} onClick={() => toggle(i)}
            aria-pressed={!hidden.has(i)} title={hidden.has(i) ? "Show" : "Hide"}>
            <i style={{ background: color(i) }} />
            {s.name}{u ? ` (${u})` : ""}
          </button>
        );
      })}
    </div>
  );
}

function CompareView({ spec }: { spec: ChartSpec }) {
  const idx = (name: string | undefined, fallback: number) => {
    const i = spec.series.findIndex((s) => s.name.toLowerCase() === (name ?? "").toLowerCase());
    return i >= 0 ? i : fallback;
  };
  const [xi, setXi] = useState(() => idx(spec.x, 0));
  const [yi, setYi] = useState(() => idx(spec.y, 1));
  const [lag, setLag] = useState(spec.lag === 1 ? 1 : 0);
  const [hover, setHover] = useState<number | null>(null);
  const X = spec.series[xi], Y = spec.series[yi];
  const xu = unitOf(spec, X), yu = unitOf(spec, Y);

  // Point k pairs X at label k with Y at label k + lag.
  const pts = useMemo(() => {
    const out: { k: number; x: number; y: number }[] = [];
    for (let k = 0; k + lag < spec.labels.length; k++) {
      const x = X.values[k], y = Y.values[k + lag];
      if (x !== null && y !== null) out.push({ k, x, y });
    }
    return out;
  }, [X, Y, lag, spec.labels.length]);
  const f = fit(pts.map((p) => [p.x, p.y]));
  const [x0, x1] = range(pts.map((p) => p.x), false);
  const [y0, y1] = range(pts.map((p) => p.y), false);
  const sx = (v: number) => L + ((v - x0) / (x1 - x0 || 1)) * PW;
  const sy = (v: number) => T + PH - ((v - y0) / (y1 - y0 || 1)) * PH;
  const hp = hover === null ? null : pts[hover];

  const tip: Tip | null = hp
    ? {
        x: sx(hp.x) / W,
        y: Math.max(0, sy(hp.y) / H - 0.2),
        lines: [
          { text: lag ? `${spec.labels[hp.k]} → ${spec.labels[hp.k + lag]}` : spec.labels[hp.k], bold: true },
          { text: `${X.name}: ${withUnit(hp.x, xu)}` },
          { text: `${Y.name}${lag ? " (next day)" : ""}: ${withUnit(hp.y, yu)}` },
        ],
      }
    : null;

  return (
    <>
      <div className="loki-ui-tools">
        <label>X <select value={xi} onChange={(e) => setXi(Number(e.target.value))}>
          {spec.series.map((s, i) => <option key={i} value={i}>{s.name}</option>)}
        </select></label>
        <label>Y <select value={yi} onChange={(e) => setYi(Number(e.target.value))}>
          {spec.series.map((s, i) => <option key={i} value={i}>{s.name}</option>)}
        </select></label>
        <label className="loki-ui-check">
          <input type="checkbox" checked={lag === 1} onChange={(e) => setLag(e.target.checked ? 1 : 0)} />
          Y from the next day
        </label>
      </div>
      <div className="loki-ui-plot">
        <svg className="loki-ui-chart" viewBox={`0 0 ${W} ${H}`} role="img" aria-label={`${X.name} vs ${Y.name}`}
          onMouseLeave={() => setHover(null)}>
          {ticks(y0, y1).map((t) => (
            <g key={`y${t}`}>
              <line x1={L} x2={W - R} y1={sy(t)} y2={sy(t)} className="grid" />
              <text x={L - 6} y={sy(t) + 4} textAnchor="end" className="axis">{fmtNum(t)}</text>
            </g>
          ))}
          {ticks(x0, x1).map((t) => (
            <text key={`x${t}`} x={sx(t)} y={H - B + 16} textAnchor="middle" className="axis">{fmtNum(t)}</text>
          ))}
          <text x={W - R} y={H - 4} textAnchor="end" className="axis">{X.name}{xu ? ` (${xu})` : ""} →</text>
          <text x={L} y={T + 2} className="axis" dy={-2} dx={4}>↑ {Y.name}{yu ? ` (${yu})` : ""}</text>
          {f && (
            <line className="trend" x1={sx(x0)} y1={sy(f.intercept + f.slope * x0)} x2={sx(x1)} y2={sy(f.intercept + f.slope * x1)}
              clipPath="url(#loki-ui-clip)" />
          )}
          <clipPath id="loki-ui-clip"><rect x={L} y={T} width={PW} height={PH} /></clipPath>
          {pts.map((p, i) => (
            <circle key={i} cx={sx(p.x)} cy={sy(p.y)} r={hover === i ? 6 : 4} fill={color(yi)}
              opacity={hover === null || hover === i ? 0.9 : 0.4} stroke="var(--bg0)" strokeWidth={1}
              onMouseEnter={() => setHover(i)} onClick={() => setHover(i)} />
          ))}
        </svg>
        <Tooltip tip={tip} />
      </div>
      <div className="loki-ui-stats">
        {f ? (
          <>
            <b>r = {f.r.toFixed(2)}</b> · {strength(f.r)} · n = {f.n} · trend: {f.slope >= 0 ? "+" : ""}
            {fmtNum(f.slope)}{yu ? ` ${yu}` : ""} {Y.name} per 1{xu ? ` ${xu}` : ""} {X.name}
            {f.n < 10 && <span className="loki-ui-note"> · few points; treat as a hint</span>}
          </>
        ) : (
          <span className="loki-ui-note">Not enough paired points ({pts.length}) for a trend line.</span>
        )}
      </div>
    </>
  );
}

export function UiChart({ spec }: { spec: ChartSpec }) {
  const canCompare = spec.series.length >= 2;
  const [view, setView] = useState<"time" | "compare">(canCompare && spec.view === "compare" ? "compare" : "time");
  const [hidden, setHidden] = useState<Set<number>>(new Set());
  const toggle = (i: number) =>
    setHidden((h) => {
      const next = new Set(h);
      if (next.has(i)) next.delete(i);
      else if (next.size < spec.series.length - 1) next.add(i); // keep at least one visible
      return next;
    });
  return (
    <>
      {canCompare && (
        <div className="loki-ui-tabs" role="tablist">
          <button type="button" role="tab" aria-selected={view === "time"} onClick={() => setView("time")}>
            {spec.kind === "bar" ? "Chart" : "Over time"}
          </button>
          <button type="button" role="tab" aria-selected={view === "compare"} onClick={() => setView("compare")}>
            Compare (scatter)
          </button>
        </div>
      )}
      {view === "time" ? <TimeView spec={spec} hidden={hidden} toggle={toggle} /> : <CompareView spec={spec} />}
    </>
  );
}
