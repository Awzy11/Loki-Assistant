import { useMemo, useState, type ReactNode } from "react";
import { UiChart, type ChartSpec } from "./GenChart";
import { UiForm, validForm, type FormSpec } from "./GenForm";
import {
  UiChoices, UiDecisions, UiSchedule, UiTimeline, toMin,
  type ChoicesSpec, type DecisionsSpec, type PlanDay, type ScheduleSpec, type TimelineSpec,
} from "./GenPlan";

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
export interface CardsSpec {
  type: "cards";
  title?: string;
  items: { title: string; subtitle?: string; badge?: string; fields?: Record<string, Cell>; body?: string }[];
}
export type UiSpec = TableSpec | ChartSpec | CardsSpec | ChoicesSpec | DecisionsSpec | TimelineSpec | ScheduleSpec | FormSpec;

/** Checks a days list for timeline/schedule; times are "HH:MM", omitted start = all day. */
function badDays(days: unknown): string | null {
  if (!Array.isArray(days) || days.length === 0) return "days must be a non-empty list";
  for (const d of days as PlanDay[]) {
    if (!d || !isStr(d.label)) return "each day needs a label";
    if (d.date !== undefined && !isStr(d.date)) return "day.date must be a string";
    if (d.events === undefined) d.events = [];
    if (!Array.isArray(d.events)) return "day.events must be a list";
    for (const e of d.events) {
      if (!e || !isStr(e.title)) return "each event needs a title";
      if (e.start !== undefined && toMin(e.start) === null) return `bad start time "${e.start}" (use HH:MM)`;
      if (e.end !== undefined && toMin(e.end) === null) return `bad end time "${e.end}" (use HH:MM)`;
    }
  }
  return null;
}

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
  // A scatter is a chart opened on its Compare view.
  if (o.type === "scatter") {
    o.type = "chart";
    o.view = "compare";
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
          (s) =>
            s && isStr(s.name) && Array.isArray(s.values) && s.values.length === n &&
            s.values.every((x: unknown) => x === null || isNum(x)) && (s.unit === undefined || isStr(s.unit)),
        )
      )
        return "chart.series must be [{name, values, unit?}] with one number (or null) per label";
      if (o.lag !== undefined && o.lag !== 0 && o.lag !== 1) return "chart.lag must be 0 or 1";
      return o as unknown as ChartSpec;
    }
    case "choices": {
      if (!Array.isArray(o.options) || o.options.length === 0 || !o.options.every((x) => x && isStr(x.label)))
        return "choices.options must each have a label";
      return o as unknown as ChoicesSpec;
    }
    case "decisions": {
      if (!Array.isArray(o.actions) || o.actions.length === 0 || !o.actions.every(isStr)) return "decisions.actions must be a list of strings";
      if (!Array.isArray(o.items) || !o.items.every((x) => x && isStr(x.title))) return "decisions.items must each have a title";
      return o as unknown as DecisionsSpec;
    }
    case "timeline": {
      const bad = badDays(o.days);
      return bad ? `timeline: ${bad}` : (o as unknown as TimelineSpec);
    }
    case "schedule": {
      const bad = badDays(o.days);
      if (bad) return `schedule: ${bad}`;
      if (o.unscheduled === undefined) o.unscheduled = [];
      if (!Array.isArray(o.unscheduled) || !o.unscheduled.every((x) => x && isStr(x.title) && (x.minutes === undefined || isNum(x.minutes))))
        return "schedule.unscheduled must be [{title, minutes?}]";
      return o as unknown as ScheduleSpec;
    }
    case "form": {
      const bad = validForm(o);
      return bad ?? (o as unknown as FormSpec);
    }
    case "cards": {
      if (!Array.isArray(o.items) || !o.items.every((i) => i && isStr(i.title))) return "cards.items must each have a title";
      return o as unknown as CardsSpec;
    }
    default:
      return `unknown type ${JSON.stringify(o.type)} (use table, chart, cards, choices, decisions, timeline, schedule or form)`;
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
  else if (spec.type === "choices") body = <UiChoices spec={spec} />;
  else if (spec.type === "decisions") body = <UiDecisions spec={spec} />;
  else if (spec.type === "timeline") body = <UiTimeline spec={spec} />;
  else if (spec.type === "schedule") body = <UiSchedule spec={spec} />;
  else if (spec.type === "form") body = <UiForm spec={spec} />;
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
