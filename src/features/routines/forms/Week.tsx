import { useState } from "react";
import { navigate } from "../../../router";
import { Card, Choice, forget, Loading, Page, plain, SaveBar, signature, Text, useAction, useDraft, useForm } from "./common";

type Item = { text: string; group: string; done: boolean; state: string; estimate: string; actual: string; file: string; day: string; time: string; note: string; archive: boolean; new: boolean; entry?: string };
type Block = { time: string; kind: string; what: string };

const GROUPS = ["School", "Physical Fitness", "Home", "Personal / Admin", "Projects / Research"];

/** The same reading of "1h", "~20m", "4h45m" as the server. */
export function hours(s: string): number | null {
  const m = /(\d+(?:\.\d+)?)\s*(h|hr|hrs|hours?|m|min|mins|minutes?)(?:\s*(\d{1,2})\s*m)?/i.exec(s);
  if (!m) return null;
  return m[2].toLowerCase().startsWith("h") ? Number(m[1]) + (m[3] ? Number(m[3]) / 60 : 0) : Number(m[1]) / 60;
}
const round = (n: number) => Math.round(n * 100) / 100;

function WeekPicker({ week, onChange }: { week: string; onChange: (w: string) => void }) {
  return <input type="week" aria-label="Week" value={week} onChange={(e) => e.target.value && onChange(e.target.value)} />;
}

// ---------- planning ----------

/** The check's questions, in the order the server reads and writes them. */
const CHECK = [
  ["Cut", "What am I carrying that I shouldn't be?"],
  ["Pace", "What's one thing I'm rushing that deserves more time?"],
  ["Quality", "What does doing this week's work well look like?"],
  ["Mission", "Does this week reflect what matters right now?"],
  ["Permanent notes", "Is there one pattern to apply this week?"],
] as const;

type BowData = { week: string; monday: string; path: string; items: Item[]; change: string; days: { date: string; name: string; events: Block[] }[]; inbox: number; backlog: { title: string; area: string; group: string }[]; available: string; goal: string; priorities: string[]; check: string[]; exists: boolean; wip: number; reviewed: boolean };

function Plan({ data, setWeek, reload }: { data: BowData; setWeek: (w: string) => void; reload: () => void }) {
  const key = `bow-${data.week}`;
  const [p, set] = useDraft(key, () => ({ items: data.items, available: data.available, retro_answer: "", stubs: true, goal: data.goal, priorities: [0, 1, 2].map((i) => data.priorities[i] ?? ""), check: CHECK.map((_, i) => data.check[i] ?? "") }), signature([data.items, data.goal, data.priorities, data.check]));
  const a = useAction("bow");
  const [add, setAdd] = useState("");
  const [group, setGroup] = useState(GROUPS[3]);
  const edit = (i: number, patch: Partial<Item>) => set({ ...p, items: p.items.map((x, j) => (j === i ? { ...x, ...patch } : x)) });
  const counted = p.items.filter((i) => !i.done && (i.state === "active" || i.state === "queue"));
  const active = p.items.filter((i) => !i.done && i.state === "active").length;
  const committed = counted.reduce((s, i) => s + (hours(i.estimate) ?? 0), 0);
  const unestimated = counted.filter((i) => hours(i.estimate) === null).length;
  const available = Number(p.available) || 0;
  const pct = available > 0 ? Math.round(((available - committed) / available) * 100) : 0;
  const addItem = () => {
    const t = add.trim();
    if (!t) return;
    const known = data.backlog.find((b) => b.title === t);
    set({ ...p, items: [...p.items, { text: known ? `[[${known.title}]]` : t, group: known?.group ?? group, done: false, state: "queue", estimate: "", actual: "", file: "", day: "", time: "", note: "", archive: false, new: true }] });
    setAdd("");
  };
  return (
    <Page title="Plan the week" command="/bow" wide extra={<><WeekPicker week={data.week} onChange={setWeek} /><button type="button" className="loki-chipbtn" onClick={() => navigate("/routine/eow")}>Close a week</button></>}>
      <Card title="Goal and last week">
        {!data.exists && <p className="mx-meta">There's no sprint note for this week yet. Saving creates it from your template.</p>}
        <Text label="Sprint goal" hint="One sentence: what does a successful week look like?" value={p.goal} onChange={(goal) => set({ ...p, goal })} />
        <div className="rf-field">
          <span className="rf-label">Top 3 priorities</span>
          {p.priorities.map((x, i) => <input type="text" key={i} value={x} placeholder={`${i + 1}`} aria-label={`Priority ${i + 1}`} onChange={(e) => set({ ...p, priorities: p.priorities.map((y, j) => (j === i ? e.target.value : y)) })} />)}
        </div>
        <Text label={data.change ? `Last week's change: "${plain(data.change)}". Is this week set up differently because of it?` : "Is this week set up differently from last week?"} value={p.retro_answer} onChange={(retro_answer) => set({ ...p, retro_answer })} />
        {data.inbox > 0 && <button type="button" className="loki-chipbtn" onClick={() => navigate("/routine/inbox")}>{data.inbox} in the inbox: triage ▸</button>}
      </Card>
      <details className="mx-card"><summary>Slow Productivity Check ({p.check.filter((x) => x.trim()).length} of {CHECK.length} answered, optional)</summary>
        {CHECK.map(([label, hint], i) => <Text key={label} label={label} hint={hint} value={p.check[i]} onChange={(v) => set({ ...p, check: p.check.map((y, j) => (j === i ? v : y)) })} />)}
      </details>
      <Card title={<>Sprint backlog <small className={active > data.wip ? "tk-err" : "mx-meta"}>Active {active}/{data.wip}</small></>}>
        {p.items.map((it, i) => (
          <div key={`${it.group}-${it.text}-${i}`} className={`rf-item ${it.state === "cut" ? "off" : ""}`}>
            <div className="rf-item-body">
              <span className={it.done ? "rf-struck" : ""}>{plain(it.text)} <small className="mx-meta">{it.group}{it.new ? " · new" : ""}</small></span>
              {!it.done && (
                <div className="rf-line">
                  <Choice label={`State of ${it.text}`} options={[["active", "Active"], ["queue", "Queue"], ["keep", "Listed"], ["cut", "Cut"]]} value={it.state} onChange={(state) => edit(i, { state: state || "keep" })} />
                  <input type="text" className="rf-short" value={it.estimate} placeholder="Estimate" aria-label="Estimate" onChange={(e) => edit(i, { estimate: e.target.value })} />
                  {it.state === "active" && (
                    <>
                      <select aria-label="Day" value={it.day} onChange={(e) => edit(i, { day: e.target.value })}>
                        <option value="">When?</option>
                        {data.days.map((d) => <option key={d.date} value={d.date}>{d.name}</option>)}
                      </select>
                      <input type="text" className="rf-short" value={it.time} placeholder="1600–1700" aria-label="Time" onChange={(e) => edit(i, { time: e.target.value })} />
                    </>
                  )}
                </div>
              )}
              {it.day && <small className="mx-meta">That day: {data.days.find((d) => d.date === it.day)?.events.map((e) => `${e.time} ${plain(e.what)}`).join(" · ") || "nothing on the calendar"}</small>}
            </div>
          </div>
        ))}
        <div className="rf-line">
          <input type="text" list="rf-backlog" value={add} placeholder="Add a task, or pick a backlog item" aria-label="New task" onChange={(e) => setAdd(e.target.value)} onKeyDown={(e) => e.key === "Enter" && (e.preventDefault(), addItem())} />
          <datalist id="rf-backlog">{data.backlog.map((b) => <option key={`${b.area}-${b.title}`} value={b.title}>{b.area}</option>)}</datalist>
          <select aria-label="Group" value={group} onChange={(e) => setGroup(e.target.value)}>{GROUPS.map((g) => <option key={g}>{g}</option>)}</select>
          <button type="button" className="loki-chipbtn" disabled={!add.trim()} onClick={addItem}>+ Add</button>
        </div>
      </Card>
      <Card title="Capacity">
        <label className="rf-num rf-short">Focused hours this week<input type="text" inputMode="decimal" value={p.available} onChange={(e) => set({ ...p, available: e.target.value })} /></label>
        <p className={available > 0 && pct < 20 ? "tk-err" : ""}>Committed {round(committed)}h{unestimated ? ` (${unestimated} not estimated)` : ""}{available > 0 ? ` · Buffer ${round(available - committed)}h (${pct}%)` : ""}{available > 0 && pct < 20 ? " · below the 20% line: move something to the queue" : ""}</p>
        <label className="rf-row"><input type="checkbox" checked={p.stubs} onChange={(e) => set({ ...p, stubs: e.target.checked })} /> Create the week's missing daily notes (Mon–Fri, with calendar events)</label>
      </Card>
      <SaveBar label="Lock in the week" busy={a.busy} disabled={active > data.wip} err={a.err} done={a.done}
        onSave={() => void a.run("apply", { week: data.week, change: data.change, ...p }).then((r) => { if (r) { forget(key); reload(); } })}
        note={active > data.wip ? `At most ${data.wip} Active.` : "Existing daily-note lines are kept; planned blocks are added."} />
    </Page>
  );
}

export function Bow() {
  const [week, setWeek] = useState(() => new URLSearchParams(window.location.search).get("week") ?? "");
  const f = useForm<BowData>("bow", week ? { week } : {});
  const [kept, setKept] = useState<BowData | null>(null);
  if (f.data && f.data !== kept) setKept(f.data);
  const data = f.data ?? (kept && (!week || kept.week === week) ? kept : null);
  if (f.err) return <Page title="Plan the week" command="/bow" extra={<WeekPicker week={week} onChange={setWeek} />}><p className="tk-err" role="alert">{f.err}</p></Page>;
  return data ? <Plan key={data.week} data={data} setWeek={setWeek} reload={f.reload} /> : <Loading title="Plan the week" err="" />;
}

// ---------- closing ----------

type Day = { date: string; brief: string; watch: string; strive: string; captures: string[] };
type EowData = { week: string; items: Item[]; extra_done: string[]; days: Day[]; past_events: { date: string; text: string }[]; next: { week: string; monday: string; events: string[]; linked: string[]; boundary: string | null }; domains: string[]; inbox: number; worked: string; didnt: string; change: string; quality: string };

function Close({ data, setWeek }: { data: EowData; setWeek: (w: string) => void }) {
  const key = `eow-${data.week}`;
  const [c, set] = useDraft(key, () => ({
    items: data.items, extra: data.extra_done.map((t) => ({ t, on: true })), added: "", worked: data.worked, didnt: data.didnt, change: data.change, quality: data.quality,
    domains: data.domains.map((name) => ({ name, status: "", note: "" })), next_goal: "", priorities: ["", "", ""], remove_events: [] as string[], archive_week: false,
  }), signature(data.items));
  const a = useAction("eow");
  const edit = (i: number, patch: Partial<Item>) => set({ ...c, items: c.items.map((x, j) => (j === i ? { ...x, ...patch } : x)) });
  const extra_done = [...c.extra.filter((x) => x.on).map((x) => x.t), ...c.added.split("\n").map((s) => s.trim()).filter(Boolean)];
  const missing = c.items.filter((i) => i.done && i.estimate && !i.actual);
  const draft = async () => {
    const r = await a.run<{ worked?: string; didnt?: string; change?: string }>("draft", { week: data.week, items: c.items, extra_done });
    if (r) set((cur) => ({ ...cur, worked: cur.worked || r.worked || "", didnt: cur.didnt || r.didnt || "", change: cur.change || r.change || "" }));
  };
  const save = () => {
    const arch = c.items.filter((i) => i.done && i.archive && i.file);
    const lines = [
      arch.length ? `Archive ${arch.length} backlog note(s): ${arch.map((i) => plain(i.text)).join("; ")}` : "",
      c.remove_events.length ? `Remove ${c.remove_events.length} past day(s) from the calendar` : "",
      c.archive_week ? "Move this week's sprint and daily notes to the archive" : "",
      !c.next_goal.trim() ? "No goal for next week yet." : "",
      missing.length ? `${missing.length} finished item(s) have no actual hours, so they won't be logged.` : "",
    ].filter(Boolean);
    if (lines.length && !window.confirm(`Close ${data.week}?\n\n• ${lines.join("\n• ")}`)) return;
    void a.run("apply", { week: data.week, ...c, extra_done }).then((r) => { if (r) forget(key); });
  };
  return (
    <Page title="Close the week" command="/eow" wide extra={<><WeekPicker week={data.week} onChange={setWeek} /><button type="button" className="loki-chipbtn" onClick={() => navigate("/routine/bow")}>Plan a week</button></>}>
      <Card title="Sprint tasks">
        {c.items.map((it, i) => (
          <div key={`${it.group}-${it.text}`} className="rf-item">
            <input type="checkbox" checked={it.done} aria-label={`Done: ${it.text}`} onChange={(e) => edit(i, { done: e.target.checked, archive: e.target.checked && !!it.file })} />
            <div className="rf-item-body">
              <span>{plain(it.text)} <small className="mx-meta">{it.group}</small></span>
              {it.done ? (
                <div className="rf-line">
                  <input type="text" className="rf-short" value={it.estimate} placeholder="Estimate" aria-label="Estimate" onChange={(e) => edit(i, { estimate: e.target.value })} />
                  <input type="text" className="rf-short" value={it.actual} placeholder="Actual" aria-label="Actual" onChange={(e) => edit(i, { actual: e.target.value })} />
                  {it.file && <label className="rf-row"><input type="checkbox" checked={it.archive} onChange={(e) => edit(i, { archive: e.target.checked })} /> Archive its backlog note</label>}
                </div>
              ) : <input type="text" value={it.note} placeholder="Why it carries over, and when (optional)" aria-label="Carry note" onChange={(e) => edit(i, { note: e.target.value })} />}
            </div>
          </div>
        ))}
      </Card>
      <Card title="Done outside the sprint">
        {c.extra.map((x, i) => <label key={i} className="rf-row"><input type="checkbox" checked={x.on} onChange={(e) => set({ ...c, extra: c.extra.map((y, j) => (j === i ? { ...y, on: e.target.checked } : y)) })} /> {plain(x.t)}</label>)}
        <Text label="Anything else (one per line)" value={c.added} onChange={(added) => set({ ...c, added })} />
      </Card>
      <details className="mx-card"><summary>The week day by day ({data.days.length} notes)</summary>
        {data.days.map((d) => (
          <div key={d.date} className="rf-field"><b>{d.date}</b>
            {d.brief && <span>{plain(d.brief)}</span>}
            {d.watch && <small className="mx-meta">Watch for: {plain(d.watch)}</small>}
            {d.strive && <small className="mx-meta">Strive for: {plain(d.strive)}</small>}
            {d.captures.length > 0 && <small className="mx-meta">Captures to check: {d.captures.map((x) => plain(x.replace(/^\s*- /, ""))).join(" · ")}</small>}
          </div>
        ))}
        {data.inbox > 0 && <button type="button" className="loki-chipbtn" onClick={() => navigate("/routine/inbox")}>{data.inbox} in the inbox: triage ▸</button>}
      </details>
      <Card title="Retrospective">
        <button type="button" className="loki-chipbtn" disabled={a.busy !== ""} onClick={() => void draft()}>{a.busy === "draft" ? "Drafting…" : "✎ Draft the empty ones (local model)"}</button>
        <Text label="What worked" value={c.worked} onChange={(worked) => set({ ...c, worked })} />
        <Text label="What didn't" value={c.didnt} onChange={(didnt) => set({ ...c, didnt })} />
        <Text label="One thing to change next week" hint="An easy default with a free opt-out works better than a rule." value={c.change} onChange={(change) => set({ ...c, change })} />
        <Text label="Quality: what are you proud of?" value={c.quality} onChange={(quality) => set({ ...c, quality })} />
      </Card>
      <Card title="By domain">
        {c.domains.map((d, i) => (
          <div key={d.name} className="rf-field"><span className="rf-label">{d.name}</span>
            <Choice label={d.name} options={["on track", "at risk", "stalled"]} value={d.status} onChange={(status) => set({ ...c, domains: c.domains.map((x, j) => (j === i ? { ...x, status } : x)) })} />
            <input type="text" value={d.note} placeholder="Note (optional)" aria-label={`${d.name} note`} onChange={(e) => set({ ...c, domains: c.domains.map((x, j) => (j === i ? { ...x, note: e.target.value } : x)) })} />
          </div>
        ))}
      </Card>
      {data.past_events.length > 0 && (
        <Card title="Past calendar days">
          <p className="mx-meta">Tick only days whose items are finished.</p>
          {data.past_events.map((d) => (
            <label key={d.date} className="rf-row rf-top"><input type="checkbox" checked={c.remove_events.includes(d.date)} onChange={(e) => set({ ...c, remove_events: e.target.checked ? [...c.remove_events, d.date] : c.remove_events.filter((x) => x !== d.date) })} /> <span className="rf-pre">{plain(d.text.replace(/^### /, ""))}</span></label>
          ))}
        </Card>
      )}
      <Card title={`Next week (${data.next.week})`}>
        <Text label="Sprint goal" hint="One sentence: what does a good week look like?" value={c.next_goal} onChange={(next_goal) => set({ ...c, next_goal })} />
        <div className="rf-field"><span className="rf-label">Top 3 priorities</span>
          {[0, 1, 2].map((i) => <input key={i} type="text" aria-label={`Priority ${i + 1}`} placeholder={`${i + 1}`} value={c.priorities[i]} onChange={(e) => set({ ...c, priorities: c.priorities.map((x, j) => (j === i ? e.target.value : x)) })} />)}
        </div>
        {data.next.boundary && <p>A new month or quarter starts: <b>{data.next.boundary}</b> will be added.</p>}
        {data.next.linked.length > 0 && <p className="mx-meta">Backlog items dated next week: {data.next.linked.map(plain).join(" · ")}</p>}
        {data.next.events.length > 0 && <ul>{data.next.events.map((e) => <li key={e}>{plain(e.replace(/^- /, ""))}</li>)}</ul>}
        <label className="rf-row"><input type="checkbox" checked={c.archive_week} onChange={(e) => set({ ...c, archive_week: e.target.checked })} /> Archive {data.week} (sprint note and daily notes) after saving</label>
      </Card>
      <SaveBar label="Close the week" busy={a.busy} err={a.err} done={a.done} onSave={save} note="Archiving and removals happen only for what you ticked, after a confirmation." />
    </Page>
  );
}

export function Eow() {
  const [week, setWeek] = useState(() => new URLSearchParams(window.location.search).get("week") ?? "");
  const f = useForm<EowData>("eow", week ? { week } : {});
  if (f.err) return <Page title="Close the week" command="/eow" extra={<WeekPicker week={week} onChange={setWeek} />}><p className="tk-err" role="alert">{f.err}</p></Page>;
  return f.data ? <Close key={f.data.week} data={f.data} setWeek={setWeek} /> : <Loading title="Close the week" err="" />;
}
