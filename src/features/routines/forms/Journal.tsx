import { useState } from "react";
import { Card, forget, Loading, Page, SaveBar, Text, useAction, useDraft, useForm } from "./common";

type Data = { date: string; time: string; folder: string; recent: string[] };
type Idea = { title: string; idea?: string; want?: string; on?: boolean };

function Form({ data, reload }: { data: Data; reload: () => void }) {
  const [e, set] = useDraft("journal", () => ({ date: data.date, time: data.time, setting: "", text: "" }));
  const a = useAction("journal");
  const [saved, setSaved] = useState<{ path: string; text: string } | null>(null);
  const [ideas, setIdeas] = useState<{ notes: Idea[]; wants: Idea[] } | null>(null);

  const save = async () => {
    const r = await a.run<{ path: string }>("save", e);
    if (r) { setSaved({ path: r.path, text: e.text }); setIdeas(null); forget("journal"); }
  };
  const suggest = async () => {
    if (!saved) return;
    const r = await a.run<{ notes: Idea[]; wants: Idea[] }>("ideas", { text: saved.text });
    if (r) setIdeas({ notes: r.notes ?? [], wants: r.wants ?? [] });
  };
  const list = (k: "notes" | "wants", heading: string) => ideas && ideas[k].length > 0 && (
    <div className="rf-field"><span className="rf-label">{heading}</span>
      {ideas[k].map((x, i) => (
        <label key={i} className="rf-row"><input type="checkbox" checked={!!x.on} onChange={(ev) => setIdeas({ ...ideas, [k]: ideas[k].map((y, j) => (j === i ? { ...y, on: ev.target.checked } : y)) })} /> <span><b>{x.title}</b> {x.idea ?? x.want}</span></label>
      ))}
    </div>
  );

  if (saved) {
    return (
      <Page title="Journal" command="/journal">
        <Card title="Saved">
          <p>{saved.path}</p>
          <div className="bi-acts">
            <button type="button" className="loki-chipbtn" onClick={() => { setSaved(null); reload(); }}>New entry</button>
            <button type="button" className="loki-chipbtn" disabled={a.busy !== ""} onClick={() => void suggest()}>{a.busy === "ideas" ? "Reading…" : "✎ Suggest note ideas (local model)"}</button>
          </div>
        </Card>
        {ideas && (
          <Card title="Suggestions">
            {ideas.notes.length + ideas.wants.length === 0 && <p className="mx-meta">Nothing stood out. That's a normal result.</p>}
            {list("notes", "Permanent note stubs")}
            {list("wants", "Found wants")}
          </Card>
        )}
        {ideas && ideas.notes.length + ideas.wants.length > 0
          ? <SaveBar label="File the ticked ones" busy={a.busy} disabled={![...ideas.notes, ...ideas.wants].some((x) => x.on)} err={a.err} done={a.done} onSave={() => void a.run("file", { source: saved.path, notes: ideas.notes.filter((x) => x.on), wants: ideas.wants.filter((x) => x.on) })} />
          : a.err && <p className="tk-err" role="alert">{a.err}</p>}
      </Page>
    );
  }
  return (
    <Page title="Journal" command="/journal">
      <Card>
        <div className="rf-nums">
          <label className="rf-num">Date<input type="date" value={e.date} onChange={(ev) => set({ ...e, date: ev.target.value })} /></label>
          <label className="rf-num">Time<input type="time" value={e.time} onChange={(ev) => set({ ...e, time: ev.target.value })} /></label>
        </div>
        <Text line label="Setting" hint="Morning coffee, after the run…" value={e.setting} onChange={(setting) => set({ ...e, setting })} />
        <label className="rf-field"><span className="rf-label">Entry</span><textarea className="rf-journal" rows={14} value={e.text} onChange={(ev) => set({ ...e, text: ev.target.value })} spellCheck /></label>
      </Card>
      {data.recent.length > 0 && <p className="mx-meta">Recent: {data.recent.map((r) => r.replace(/\.md$/, "")).join(" · ")}</p>}
      <SaveBar label="Save entry" busy={a.busy} disabled={!e.text.trim()} err={a.err} done={a.done} onSave={() => void save()} note="Saved exactly as written." />
    </Page>
  );
}

export default function Journal() {
  const f = useForm<Data>("journal");
  return f.data ? <Form data={f.data} reload={f.reload} /> : <Loading title="Journal" err={f.err} />;
}
