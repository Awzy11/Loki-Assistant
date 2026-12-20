import { useState } from "react";
import { navigate } from "../../../router";
import { Card, Choice, forget, Loading, Page, plain, SaveBar, Text, useAction, useDraft, useForm } from "./common";

type Row = { name: string; a: string; b: string; c: string };
type Sect = { heading: string; text: string; was: string };
type Week = { week: string; goal: string; completed: string; returned: string; worked: string; didnt: string };
type Note = { name: string; text: string };
type Data = {
  period: string; path: string; exists: boolean; domains: string[]; priorities: Sect[]; vision?: Sect[]; weeks: Week[]; previous: Note[]; months?: Note[];
  answers: { domains: Row[]; changed?: string; flagged?: string; vision?: Row[]; priorities_changed?: string; vision_changed?: string; north_star?: Row[] };
};

const STATUS: [string, string][] = [["✅ on track", "✅ On track"], ["⚠️ at risk", "⚠️ At risk"], ["❌ dropped", "❌ Dropped"], ["🔄 evolving", "🔄 Evolving"]];
const VISION = ["Work / Career", "Home / Family", "Physical Fitness", "Financial / FIRE", "Projects"];
const rows = (names: string[], have: Row[] = []) => names.map((name) => have.find((r) => r.name === name) ?? { name, a: "", b: "", c: "" });

function Weeks({ weeks }: { weeks: Week[] }) {
  return (
    <details className="mx-card"><summary>Recent weeks ({weeks.length})</summary>
      {weeks.map((w) => (
        <div key={w.week} className="rf-field"><b>{w.week}</b> <span>{plain(w.goal)}</span>
          {(["completed", "returned", "worked", "didnt"] as const).map((k) => w[k] && <small key={k} className="mx-meta rf-pre">{k === "didnt" ? "Didn't work" : k[0].toUpperCase() + k.slice(1)}: {plain(w[k])}</small>)}
        </div>
      ))}
    </details>
  );
}
function Notes({ title, notes }: { title: string; notes: Note[] }) {
  if (!notes.length) return null;
  return <details className="mx-card"><summary>{title}</summary>{notes.map((n) => <div key={n.name}><b>{n.name}</b><p className="rf-pre">{plain(n.text)}</p></div>)}</details>;
}

function Form({ kind, data, setPeriod }: { kind: "bom" | "boq"; data: Data; setPeriod: (p: string) => void }) {
  const q = kind === "boq";
  const key = `${kind}-${data.period}`;
  const [r, set] = useDraft(key, () => ({
    domains: rows(data.domains, data.answers.domains), vision: rows(VISION, data.answers.vision), north_star: rows(data.domains, data.answers.north_star),
    changed: data.answers.changed ?? "", flagged: data.answers.flagged ?? "", priorities_changed: data.answers.priorities_changed ?? "", vision_changed: data.answers.vision_changed ?? "",
    priorities: data.priorities, long_term: data.vision ?? [],
  }));
  const a = useAction(kind);
  const [hint, setHint] = useState<Record<string, string>>({});
  const row = (list: "domains" | "vision" | "north_star", i: number, patch: Partial<Row>) => set({ ...r, [list]: r[list].map((x, j) => (j === i ? { ...x, ...patch } : x)) });
  const sect = (list: "priorities" | "long_term", i: number, text: string) => set({ ...r, [list]: r[list].map((x, j) => (j === i ? { ...x, text } : x)) });
  const suggest = async () => {
    const res = await a.run<{ suggestions: { domain: string; status: string; note: string }[] }>("suggest", { period: data.period });
    if (res && Array.isArray(res.suggestions)) setHint(Object.fromEntries(res.suggestions.map((s) => [s.domain, [s.status, s.note].filter(Boolean).join(": ")])));
  };
  const edited = (l: Sect[]) => l.filter((s) => s.text.trim() !== s.was.trim() && s.text.trim());
  const save = () => {
    const changes = q ? [...edited(r.priorities).map((s) => `Current Priorities: ${s.heading.replace(/^## /, "")}`), ...edited(r.long_term).map((s) => `Long-Term Vision: ${s.heading.replace(/^## /, "")}`)] : [];
    if (changes.length && !window.confirm(`This rewrites these sections:\n\n• ${changes.join("\n• ")}`)) return;
    void a.run("apply", { period: data.period, ...r }).then((x) => { if (x) forget(key); });
  };
  const title = q ? "Quarterly review" : "Monthly check-in";
  return (
    <Page title={title} command={`/${kind}`} wide extra={<>
      {q ? <select aria-label="Quarter" value={data.period} onChange={(e) => setPeriod(e.target.value)}>
        {[-1, 0, 1].map((d) => { const [y, n] = data.period.split("-Q").map(Number); const t = y * 4 + (n - 1) + d; const p = `${Math.floor(t / 4)}-Q${(t % 4) + 1}`; return <option key={p}>{p}</option>; })}
      </select> : <input type="month" aria-label="Month" value={data.period} onChange={(e) => e.target.value && setPeriod(e.target.value)} />}
      <button type="button" className="loki-chipbtn" onClick={() => navigate(`/routine/${q ? "bom" : "boq"}`)}>{q ? "Monthly" : "Quarterly"}</button>
    </>}>
      {data.exists && <p className="mx-meta">{data.path} already exists; its answers are filled in below.</p>}
      <Weeks weeks={data.weeks} />
      <Notes title={q ? "Monthly check-ins" : "Last check-in"} notes={q ? data.months ?? [] : data.previous} />
      <Card title={q ? "1. Domain deep reset" : "1. Status by domain"}>
        <button type="button" className="loki-chipbtn" disabled={a.busy !== ""} onClick={() => void suggest()}>{a.busy === "suggest" ? "Reading your weeks…" : "✎ Propose a status (local model)"}</button>
        {r.domains.map((d, i) => (
          <div key={d.name} className="rf-field"><span className="rf-label"><b>{d.name}</b></span>
            {data.priorities.find((s) => s.heading === `## ${d.name}`) && <details><summary>Stated priority</summary><p className="rf-pre">{plain(data.priorities.find((s) => s.heading === `## ${d.name}`)!.was)}</p></details>}
            {hint[d.name] && <small className="mx-meta">Model proposes: {hint[d.name]}</small>}
            <Choice label={d.name} options={STATUS} value={d.a} onChange={(v) => row("domains", i, { a: v })} />
            <textarea rows={2} aria-label={`${d.name} ${q ? "shipped" : "note"}`} placeholder={q ? "What shipped or changed" : "Note: name the blocker, or why it was dropped"} value={d.b} onChange={(e) => row("domains", i, { b: e.target.value })} />
            {q && <><small className="mx-meta">Still matches Current Priorities?</small><Choice label={`${d.name} matches`} options={["yes", "no", "partly"]} value={d.c} onChange={(v) => row("domains", i, { c: v })} /></>}
          </div>
        ))}
      </Card>
      {!q && (
        <Card title="2. What changed">
          <Text label="What changed this month" hint="Anything Current Priorities doesn't reflect yet?" value={r.changed} onChange={(changed) => set({ ...r, changed })} rows={3} />
          <Text label="Flagged for the next quarterly review" value={r.flagged} onChange={(flagged) => set({ ...r, flagged })} />
        </Card>
      )}
      {q && (
        <>
          <Card title="2. Check against the long-term vision">
            {r.vision.map((v, i) => (
              <div key={v.name} className="rf-field"><span className="rf-label"><b>{v.name}</b></span>
                <div className="rf-line"><small>5-year still true?</small><Choice label={`${v.name} 5 year`} options={["yes", "no", "revise"]} value={v.a} onChange={(x) => row("vision", i, { a: x })} /></div>
                <div className="rf-line"><small>10-year still true?</small><Choice label={`${v.name} 10 year`} options={["yes", "no", "revise"]} value={v.b} onChange={(x) => row("vision", i, { b: x })} /></div>
                <input type="text" aria-label={`${v.name} notes`} placeholder="Notes" value={v.c} onChange={(e) => row("vision", i, { c: e.target.value })} />
              </div>
            ))}
          </Card>
          <Card title="3. Current Priorities (edit only what changed)">
            {r.priorities.map((s, i) => <details key={s.heading}><summary>{s.heading.replace(/^## /, "")}{s.text.trim() !== s.was.trim() ? " · edited" : ""}</summary><textarea className="rf-doc" aria-label={s.heading} value={s.text} onChange={(e) => sect("priorities", i, e.target.value)} /></details>)}
            <Text label="What changed in Current Priorities" value={r.priorities_changed} onChange={(priorities_changed) => set({ ...r, priorities_changed })} />
          </Card>
          <Card title="4. Long-Term Vision (edit only what changed)">
            {r.long_term.map((s, i) => <details key={s.heading}><summary>{s.heading.replace(/^## /, "")}{s.text.trim() !== s.was.trim() ? " · edited" : ""}</summary><textarea className="rf-doc" aria-label={s.heading} value={s.text} onChange={(e) => sect("long_term", i, e.target.value)} /></details>)}
            <Text label="What changed in the vision" value={r.vision_changed} onChange={(vision_changed) => set({ ...r, vision_changed })} />
          </Card>
          <Card title="5. Next quarter's north star">
            {r.north_star.map((n, i) => <Text key={n.name} line label={n.name} value={n.a} onChange={(v) => row("north_star", i, { a: v })} />)}
            <p className="mx-meta">The knowledge↔action alignment pass isn't in this form. Run <code>/align</code> in chat when you want it.</p>
          </Card>
        </>
      )}
      <SaveBar label={q ? "Save the review" : "Save the check-in"} busy={a.busy} err={a.err} done={a.done} onSave={save} note="Blank answers are left blank." />
    </Page>
  );
}

export function Review({ kind }: { kind: "bom" | "boq" }) {
  const [period, setPeriod] = useState(() => new URLSearchParams(window.location.search).get("period") ?? "");
  const f = useForm<Data>(kind, period ? { period } : {});
  const title = kind === "boq" ? "Quarterly review" : "Monthly check-in";
  return f.data ? <Form key={f.data.period} kind={kind} data={f.data} setPeriod={setPeriod} /> : <Loading title={title} err={f.err} />;
}
