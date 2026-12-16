import { createContext, useContext, useMemo, useState, type DragEvent } from "react";

/** Generative-UI blocks that act: choices / decisions send the user's pick back as a chat
 * message; timeline draws a week grid; schedule lets the user place items on that grid and
 * send the whole plan with Apply. Nothing here writes anywhere itself — the sent message goes
 * to Loki like typed text, and any vault write still goes through Loki's normal approvals. */

/** Set by the chat screen; null elsewhere (notes, reports), where the buttons are disabled. */
export const UiSendContext = createContext<((text: string) => void) | null>(null);

export function useSend() {
  const send = useContext(UiSendContext);
  const [sent, setSent] = useState<string | null>(null);
  return {
    can: send !== null,
    sent,
    send: (text: string, label: string) => {
      if (!send) return;
      send(text);
      setSent(label);
    },
  };
}

export function SentNote({ sent, can }: { sent: string | null; can: boolean }) {
  if (sent) return <div className="loki-ui-note">Sent: {sent}</div>;
  if (!can) return <div className="loki-ui-note">Buttons work in the chat.</div>;
  return null;
}

/* ── choices ─────────────────────────────────────────────────────────────── */

export interface ChoicesSpec {
  type: "choices";
  title?: string;
  prompt?: string;
  multi?: boolean;
  options: { label: string; detail?: string; reply?: string }[];
}

export function UiChoices({ spec }: { spec: ChoicesSpec }) {
  const s = useSend();
  const [picked, setPicked] = useState<Set<number>>(new Set());
  const ask = spec.title ?? spec.prompt ?? "Choice";
  const choose = (i: number) => {
    const o = spec.options[i];
    s.send(o.reply ?? `${ask}: I choose "${o.label}".`, o.label);
  };
  const sendMulti = () => {
    const labels = [...picked].sort((a, b) => a - b).map((i) => spec.options[i].label);
    s.send(`${ask}: I choose ${labels.map((l) => `"${l}"`).join(", ")}.`, labels.join(", "));
  };
  return (
    <>
      {spec.prompt && spec.title && <div className="loki-ui-prompt">{spec.prompt}</div>}
      <div className="loki-ui-options">
        {spec.options.map((o, i) => (
          <button
            key={i}
            type="button"
            className={`loki-ui-option${picked.has(i) ? " on" : ""}`}
            disabled={!s.can || (!!s.sent && !spec.multi)}
            aria-pressed={spec.multi ? picked.has(i) : undefined}
            onClick={() =>
              spec.multi
                ? setPicked((p) => {
                    const n = new Set(p);
                    if (n.has(i)) n.delete(i);
                    else n.add(i);
                    return n;
                  })
                : choose(i)
            }
          >
            <span className="loki-ui-option-label">{o.label}</span>
            {o.detail && <span className="loki-ui-option-detail">{o.detail}</span>}
          </button>
        ))}
      </div>
      {spec.multi && (
        <div className="loki-ui-actions">
          <button type="button" className="loki-ui-primary" disabled={!s.can || picked.size === 0} onClick={sendMulti}>
            Send {picked.size || ""} choice{picked.size === 1 ? "" : "s"}
          </button>
        </div>
      )}
      <SentNote sent={s.sent} can={s.can} />
    </>
  );
}

/* ── decisions: one action per item, sent together ───────────────────────── */

export interface DecisionsSpec {
  type: "decisions";
  title?: string;
  prompt?: string;
  actions: string[];
  items: { title: string; detail?: string; default?: string }[];
  submit?: string;
}

export function UiDecisions({ spec }: { spec: DecisionsSpec }) {
  const s = useSend();
  const [pick, setPick] = useState<(string | null)[]>(() =>
    spec.items.map((it) => (it.default && spec.actions.includes(it.default) ? it.default : null)),
  );
  const done = pick.filter(Boolean).length;
  const submit = () => {
    const lines = spec.items.map((it, i) => `- ${it.title}: ${pick[i] ?? "(no decision)"}`);
    s.send(`Decisions${spec.title ? ` — ${spec.title}` : ""}:\n${lines.join("\n")}`, `${done} decision${done === 1 ? "" : "s"}`);
  };
  return (
    <>
      {spec.prompt && <div className="loki-ui-prompt">{spec.prompt}</div>}
      <div className="loki-ui-decisions">
        {spec.items.map((it, i) => (
          <div key={i} className="loki-ui-decision">
            <div className="loki-ui-decision-text">
              <span>{it.title}</span>
              {it.detail && <small>{it.detail}</small>}
            </div>
            <div className="loki-ui-seg" role="radiogroup" aria-label={it.title}>
              {spec.actions.map((a) => (
                <button key={a} type="button" role="radio" aria-checked={pick[i] === a} className={pick[i] === a ? "on" : ""}
                  disabled={!!s.sent}
                  onClick={() => setPick((p) => p.map((v, k) => (k === i ? (v === a ? null : a) : v)))}>
                  {a}
                </button>
              ))}
            </div>
          </div>
        ))}
      </div>
      <div className="loki-ui-actions">
        <span className="loki-ui-note">{done} of {spec.items.length} decided</span>
        <button type="button" className="loki-ui-primary" disabled={!s.can || !!s.sent || done === 0} onClick={submit}>
          {spec.submit ?? "Send decisions"}
        </button>
      </div>
      <SentNote sent={s.sent} can={s.can} />
    </>
  );
}

/* ── week grid shared by timeline and schedule ───────────────────────────── */

export interface PlanEvent {
  start?: string;
  end?: string;
  title: string;
  kind?: string;
  detail?: string;
  location?: string;
  fixed?: boolean;
}
export interface PlanDay {
  label: string;
  date?: string;
  events: PlanEvent[];
}
export interface TimelineSpec {
  type: "timeline";
  title?: string;
  days: PlanDay[];
}
export interface ScheduleSpec {
  type: "schedule";
  title?: string;
  prompt?: string;
  days: PlanDay[];
  unscheduled: { title: string; minutes?: number; detail?: string }[];
  slot?: number;
  submit?: string;
}

const TIME_RE = /^([01]?\d|2[0-3]):([0-5]\d)$/;
export const toMin = (t?: string) => {
  const m = t ? TIME_RE.exec(t.trim()) : null;
  return m ? Number(m[1]) * 60 + Number(m[2]) : null;
};
const hhmm = (m: number) => `${String(Math.floor(m / 60)).padStart(2, "0")}:${String(m % 60).padStart(2, "0")}`;
const compact = (m: number) => hhmm(m).replace(":", "");
const HOUR_PX = 44;

const KIND_COLORS: Record<string, string> = {
  school: "var(--loki-ui-c2)",
  work: "var(--loki-ui-c2)",
  fitness: "var(--loki-ui-c4)",
  family: "var(--loki-ui-c1)",
  travel: "var(--loki-ui-c3)",
  focus: "var(--loki-ui-c3)",
};
const kindColor = (k?: string) => KIND_COLORS[(k ?? "").toLowerCase()] ?? "var(--text-faint)";

/** Placed block in the grid (start/end in minutes). */
interface Placed {
  writeIn?: boolean;
  id: number;
  title: string;
  start: number;
  end: number;
  kind?: string;
  detail?: string;
  location?: string;
  fixed?: boolean;
  added?: boolean;
  moved?: boolean;
  orig?: string;
}

/** Side-by-side lanes so overlapping blocks stay readable. */
function lanes(items: Placed[]) {
  const sorted = [...items].sort((a, b) => a.start - b.start || b.end - a.end);
  const laneEnd: number[] = [];
  const out = new Map<number, { lane: number; of: number }>();
  const groups: Placed[][] = [];
  let groupEnd = -1;
  for (const it of sorted) {
    if (it.start >= groupEnd) groups.push([]);
    groups[groups.length - 1].push(it);
    groupEnd = Math.max(groupEnd, it.end);
  }
  for (const g of groups) {
    laneEnd.length = 0;
    const assigned: [Placed, number][] = [];
    for (const it of g) {
      let l = laneEnd.findIndex((e) => e <= it.start);
      if (l < 0) l = laneEnd.length;
      laneEnd[l] = it.end;
      assigned.push([it, l]);
    }
    for (const [it, l] of assigned) out.set(it.id, { lane: l, of: laneEnd.length });
  }
  return out;
}

interface GridProps {
  days: { label: string; date?: string; allDay: PlanEvent[]; placed: Placed[] }[];
  from: number;
  to: number;
  slot: number;
  selectedId?: number | null;
  onBlockClick?: (day: number, p: Placed) => void;
  onSlot?: (day: number, minute: number) => void;
  onDropAt?: (day: number, minute: number, e: DragEvent) => void;
  draggable?: (p: Placed) => boolean;
  onDragStartBlock?: (day: number, p: Placed, e: DragEvent) => void;
}

function WeekGrid(g: GridProps) {
  const [info, setInfo] = useState<string | null>(null);
  const hours: number[] = [];
  for (let h = Math.floor(g.from / 60); h < Math.ceil(g.to / 60); h++) hours.push(h);
  const height = ((g.to - g.from) / 60) * HOUR_PX;
  const minuteAt = (e: { clientY: number; currentTarget: Element }) => {
    const box = e.currentTarget.getBoundingClientRect();
    const raw = g.from + ((e.clientY - box.top) / box.height) * (g.to - g.from);
    return Math.max(g.from, Math.min(g.to - g.slot, Math.floor(raw / g.slot) * g.slot));
  };
  const anyAllDay = g.days.some((d) => d.allDay.length > 0);
  return (
    <>
      <div className="loki-ui-week" style={{ gridTemplateColumns: `40px repeat(${g.days.length}, minmax(96px, 1fr))` }}>
        <div />
        {g.days.map((d, i) => (
          <div key={i} className="loki-ui-dayhead">
            <b>{d.label}</b>
            {d.date && <small>{d.date}</small>}
          </div>
        ))}
        {anyAllDay && (
          <>
            <div className="loki-ui-hour">all day</div>
            {g.days.map((d, i) => (
              <div key={i} className="loki-ui-allday">
                {d.allDay.map((e, k) => (
                  <div key={k} className="loki-ui-chipev" style={{ borderColor: kindColor(e.kind) }}
                    onClick={() => setInfo([e.title, e.location, e.detail].filter(Boolean).join(" · "))}>
                    {e.title}
                  </div>
                ))}
              </div>
            ))}
          </>
        )}
        <div className="loki-ui-hours" style={{ height }}>
          {hours.map((h) => (
            <div key={h} className="loki-ui-hour" style={{ top: ((h * 60 - g.from) / 60) * HOUR_PX }}>
              {String(h).padStart(2, "0")}00
            </div>
          ))}
        </div>
        {g.days.map((d, di) => {
          const ln = lanes(d.placed);
          return (
            <div
              key={di}
              className={`loki-ui-daycol${g.onSlot ? " placeable" : ""}`}
              style={{ height, backgroundSize: `100% ${HOUR_PX}px` }}
              onClick={g.onSlot ? (e) => e.target === e.currentTarget && g.onSlot!(di, minuteAt(e)) : undefined}
              onDragOver={g.onDropAt ? (e) => e.preventDefault() : undefined}
              onDrop={g.onDropAt ? (e) => { e.preventDefault(); g.onDropAt!(di, minuteAt(e), e); } : undefined}
            >
              {d.placed.map((p) => {
                const l = ln.get(p.id) ?? { lane: 0, of: 1 };
                const top = ((p.start - g.from) / 60) * HOUR_PX;
                const h = Math.max(18, ((p.end - p.start) / 60) * HOUR_PX - 2);
                const canDrag = g.draggable?.(p) ?? false;
                return (
                  <div
                    key={p.id}
                    className={`loki-ui-block${p.fixed ? " fixed" : ""}${p.added || p.moved ? " changed" : ""}${g.selectedId === p.id ? " selected" : ""}`}
                    style={{
                      top, height: h,
                      left: `calc(${(l.lane / l.of) * 100}% + 2px)`,
                      width: `calc(${100 / l.of}% - 4px)`,
                      borderLeftColor: kindColor(p.kind),
                    }}
                    draggable={canDrag}
                    onDragStart={canDrag ? (e) => g.onDragStartBlock?.(di, p, e) : undefined}
                    onClick={(e) => {
                      e.stopPropagation();
                      setInfo(`${p.title} · ${hhmm(p.start)}–${hhmm(p.end)}${p.location ? ` · ${p.location}` : ""}${p.detail ? ` · ${p.detail}` : ""}`);
                      g.onBlockClick?.(di, p);
                    }}
                    title={`${p.title} ${hhmm(p.start)}–${hhmm(p.end)}`}
                  >
                    <span className="t">{hhmm(p.start)}</span> {p.title}
                  </div>
                );
              })}
            </div>
          );
        })}
      </div>
      {info && <div className="loki-ui-info">{info}</div>}
    </>
  );
}

let nextId = 1;

function toPlaced(d: PlanDay) {
  const allDay: PlanEvent[] = [];
  const placed: Placed[] = [];
  for (const e of d.events) {
    const s = toMin(e.start);
    if (s === null) {
      allDay.push(e);
      continue;
    }
    const en = toMin(e.end);
    placed.push({
      id: nextId++, title: e.title, kind: e.kind, detail: e.detail, location: e.location, fixed: e.fixed,
      start: s, end: en !== null && en > s ? en : s + 60, orig: `${d.label} ${compact(s)}`,
    });
  }
  return { label: d.label, date: d.date, allDay, placed };
}

function span(days: { placed: Placed[] }[], minFrom: number, minTo: number) {
  const all = days.flatMap((d) => d.placed);
  const from = Math.min(minFrom, ...all.map((p) => Math.floor(p.start / 60) * 60));
  const to = Math.max(minTo, ...all.map((p) => Math.ceil(p.end / 60) * 60));
  return [from, to] as const;
}

export function UiTimeline({ spec }: { spec: TimelineSpec }) {
  const days = useMemo(() => spec.days.map(toPlaced), [spec]);
  const [from, to] = span(days, 24 * 60, 0);
  return <div className="loki-ui-scroll-x"><WeekGrid days={days} from={from === 24 * 60 ? 480 : from} to={to || 1080} slot={30} /></div>;
}

/* ── schedule: place items on the grid, Apply sends the plan ─────────────── */

interface TrayItem { id: number; title: string; minutes: number; detail?: string; writeIn?: boolean }

/** "Call the plumber 20m", "Grocery run 1h", "Gym 1.5h", "Read 45" → title + minutes (default 60). */
export function parseWriteIn(raw: string): { title: string; minutes: number } | null {
  const t = raw.trim();
  if (!t) return null;
  const m = t.match(/^(.*?)[\s,]+(\d+(?:\.\d+)?)\s*(h|hr|hrs|hours?|m|min|mins|minutes?)?$/i);
  if (m && m[1].trim()) {
    const n = parseFloat(m[2]);
    const mins = m[3] && /^h/i.test(m[3]) ? n * 60 : n;
    return { title: m[1].trim(), minutes: Math.min(Math.max(Math.round(mins / 5) * 5, 5), 12 * 60) };
  }
  return { title: t, minutes: 60 };
}

export function UiSchedule({ spec }: { spec: ScheduleSpec }) {
  const s = useSend();
  const slot = spec.slot && [15, 30, 60].includes(spec.slot) ? spec.slot : 30;
  const [days, setDays] = useState(() => spec.days.map(toPlaced));
  const [tray, setTray] = useState<TrayItem[]>(() =>
    spec.unscheduled.map((u) => ({ id: nextId++, title: u.title, minutes: u.minutes && u.minutes > 0 ? u.minutes : 60, detail: u.detail })),
  );
  // What's "picked up": a tray item or a movable block (tap it, then tap a slot).
  const [sel, setSel] = useState<{ from: "tray" | number; id: number } | null>(null);
  const [writeIn, setWriteIn] = useState("");
  const addWriteIn = () => {
    const w = parseWriteIn(writeIn);
    if (!w || locked) return;
    const it = { id: nextId++, title: w.title, minutes: w.minutes, writeIn: true };
    setTray((t) => [...t, it]);
    setSel({ from: "tray", id: it.id });
    setWriteIn("");
  };
  const [from, to] = span(days, 7 * 60, 21 * 60);
  const locked = !!s.sent;

  const place = (day: number, minute: number, src: { from: "tray" | number; id: number }) => {
    if (locked) return;
    if (src.from === "tray") {
      const it = tray.find((t) => t.id === src.id);
      if (!it) return;
      const end = Math.min(minute + it.minutes, 24 * 60);
      setTray((t) => t.filter((x) => x.id !== it.id));
      setDays((ds) => ds.map((d, i) => (i === day ? { ...d, placed: [...d.placed, { id: it.id, title: it.title, detail: it.detail, start: minute, end, added: true, kind: "focus", writeIn: it.writeIn }] } : d)));
    } else {
      const p = days[src.from].placed.find((x) => x.id === src.id);
      if (!p || p.fixed) return;
      const len = p.end - p.start;
      const moved: Placed = { ...p, start: minute, end: Math.min(minute + len, 24 * 60), moved: !p.added };
      setDays((ds) =>
        ds.map((d, i) => {
          let placed = d.placed;
          if (i === src.from) placed = placed.filter((x) => x.id !== p.id);
          if (i === day) placed = [...placed, moved];
          return { ...d, placed };
        }),
      );
    }
    setSel(null);
  };

  const unplace = (day: number, id: number) => {
    const p = days[day].placed.find((x) => x.id === id);
    if (!p || p.fixed || locked) return;
    setDays((ds) => ds.map((d, i) => (i === day ? { ...d, placed: d.placed.filter((x) => x.id !== id) } : d)));
    setTray((t) => [...t, { id: p.id, title: p.title, minutes: p.end - p.start, detail: p.detail, writeIn: p.writeIn }]);
    setSel(null);
  };

  const selectedBlock = sel && sel.from !== "tray" ? days[sel.from].placed.find((p) => p.id === sel.id) : null;

  const apply = () => {
    const lines: string[] = [];
    days.forEach((d) => {
      for (const p of [...d.placed].sort((a, b) => a.start - b.start)) {
        if (p.fixed) continue;
        const when = `${d.label}${d.date ? ` (${d.date})` : ""} ${compact(p.start)}–${compact(p.end)}`;
        const tag = p.writeIn ? " [write-in]" : p.added ? " [added]" : p.moved ? ` [moved from ${p.orig}]` : "";
        lines.push(`- ${when}: ${p.title}${tag}`);
      }
    });
    const left = tray.map((t) => `- ${t.title}${t.writeIn ? " [write-in]" : ""}`);
    const text =
      `Apply schedule${spec.title ? ` — ${spec.title}` : ""}:\n${lines.join("\n") || "- (nothing placed)"}` +
      (left.length ? `\nNot scheduled:\n${left.join("\n")}` : "");
    const n = lines.filter((l) => l.includes("[added]") || l.includes("[write-in]") || l.includes("[moved")).length;
    s.send(text, `schedule (${n} change${n === 1 ? "" : "s"})`);
  };

  const onDragStartTray = (it: TrayItem) => (e: DragEvent) => {
    e.dataTransfer.setData("text/plain", JSON.stringify({ from: "tray", id: it.id }));
    setSel({ from: "tray", id: it.id });
  };

  return (
    <>
      {spec.prompt && <div className="loki-ui-prompt">{spec.prompt}</div>}
      <div className="loki-ui-tray" onDragOver={(e) => e.preventDefault()}
        onDrop={(e) => {
          try {
            const src = JSON.parse(e.dataTransfer.getData("text/plain"));
            if (typeof src.from === "number") unplace(src.from, src.id);
          } catch { /* not ours */ }
        }}>
        <span className="loki-ui-note">{tray.length ? "To place:" : "Everything is placed."}</span>
        {tray.map((it) => (
          <button key={it.id} type="button" draggable={!locked} onDragStart={onDragStartTray(it)} disabled={locked}
            className={`loki-ui-trayitem${sel?.from === "tray" && sel.id === it.id ? " on" : ""}`}
            onClick={() => setSel((cur) => (cur?.from === "tray" && cur.id === it.id ? null : { from: "tray", id: it.id }))}
            title={it.detail}>
            {it.writeIn && <span className="loki-ui-wi" aria-label="write-in">✎ </span>}{it.title} <small>{it.minutes >= 60 ? `${+(it.minutes / 60).toFixed(1)}h` : `${it.minutes}m`}</small>
          </button>
        ))}
        {!locked && (
          <form className="loki-ui-writein" onSubmit={(e) => { e.preventDefault(); addWriteIn(); }}>
            <input type="text" value={writeIn} onChange={(e) => setWriteIn(e.target.value)} placeholder="Write in… e.g. Call the plumber 20m" aria-label="Write in an item" enterKeyHint="done" />
            <button type="submit" className="loki-chipbtn" disabled={!writeIn.trim()} aria-label="Add write-in">+</button>
          </form>
        )}
      </div>
      <div className="loki-ui-note loki-ui-hint">
        {locked
          ? "Sent — Loki will propose the changes."
          : sel
            ? selectedBlock
              ? <>Tap a time to move <b>{selectedBlock.title}</b>, or <button type="button" className="loki-ui-link" onClick={() => unplace(sel.from as number, sel.id)}>unschedule it</button>.</>
              : "Now tap a time in a day to place it."
            : "Tap an item, then tap a time (or drag on desktop). Tap a placed item to move or unschedule it. Grey blocks are fixed."}
      </div>
      <div className="loki-ui-scroll-x">
        <WeekGrid
          days={days}
          from={from}
          to={to}
          slot={slot}
          selectedId={sel?.id ?? null}
          onSlot={(day, m) => sel && place(day, m, sel)}
          onBlockClick={(day, p) => {
            if (locked || p.fixed) return;
            setSel((cur) => (cur?.id === p.id ? null : { from: day, id: p.id }));
          }}
          draggable={(p) => !p.fixed && !locked}
          onDragStartBlock={(day, p, e) => {
            e.dataTransfer.setData("text/plain", JSON.stringify({ from: day, id: p.id }));
          }}
          onDropAt={(day, m, e) => {
            try {
              const src = JSON.parse(e.dataTransfer.getData("text/plain"));
              place(day, m, src);
            } catch { /* not ours */ }
          }}
        />
      </div>
      <div className="loki-ui-actions">
        <button type="button" className="loki-ui-primary" disabled={!s.can || locked} onClick={apply}>
          {spec.submit ?? "Apply schedule"}
        </button>
      </div>
      <SentNote sent={s.sent} can={s.can} />
    </>
  );
}
