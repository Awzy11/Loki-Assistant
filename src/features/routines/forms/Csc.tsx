import { useState } from "react";
import { errorText, Card, Page, SaveBar, useAction } from "./common";
import { uploadSchedule } from "../../../transport";

type Item = { date: string; start: string; end: string; title: string; place: string; until: string; on: boolean; why: string };

export default function Csc() {
  const a = useAction("csc");
  const [items, setItems] = useState<Item[]>([]);
  const [text, setText] = useState("");
  const [reading, setReading] = useState("");
  const [note, setNote] = useState("");

  const take = (found: Item[], from: string) => {
    // Several files can be read one after another; the same item isn't listed twice.
    setItems((cur) => {
      const all = [...cur];
      for (const i of found) if (!all.some((x) => x.date === i.date && x.start === i.start && x.title === i.title)) all.push(i);
      return all.sort((x, y) => `${x.date}${x.start}`.localeCompare(`${y.date}${y.start}`));
    });
    setNote(found.length ? `${found.length} items read from ${from}.` : `No dated items recognised in ${from}.`);
  };
  const files = async (list: FileList | null) => {
    if (!list?.length) return;
    a.setErr("");
    for (const f of Array.from(list)) {
      setReading(f.name);
      try {
        const r = await uploadSchedule(f);
        take((r.items as Item[]) ?? [], f.name);
        if (r.text) setText(r.text);
      } catch (e) {
        a.setErr(`${f.name}: ${errorText(e)}`);
      }
    }
    setReading("");
  };
  const parse = async (action: "parse" | "ai") => {
    const r = await a.run<{ items: Item[] }>(action, { text });
    if (r) take(r.items, action === "ai" ? "the model's reading" : "the pasted text");
  };
  const edit = (i: number, patch: Partial<Item>) => setItems((cur) => cur.map((x, j) => (j === i ? { ...x, ...patch } : x)));
  const chosen = items.filter((i) => i.on).length;

  return (
    <Page title="School schedule" command="/csc-schedule" wide>
      <Card title="Add a schedule">
        <label className="rf-field"><span className="rf-label">Calendar PDF (one or more)</span>
          <input type="file" accept="application/pdf,.pdf" multiple disabled={!!reading} onChange={(e) => { void files(e.target.files); e.target.value = ""; }} />
        </label>
        {reading && <p className="mx-meta">Reading {reading}…</p>}
        <label className="rf-field"><span className="rf-label">Or paste schedule text</span><textarea rows={4} value={text} onChange={(e) => setText(e.target.value)} /></label>
        <div className="bi-acts">
          <button type="button" className="loki-chipbtn" disabled={a.busy !== "" || !text.trim()} onClick={() => void parse("parse")}>Read it</button>
          <button type="button" className="loki-chipbtn" disabled={a.busy !== "" || !text.trim()} onClick={() => void parse("ai")} title="For emails and free text the reader doesn't recognise">{a.busy === "ai" ? "The model is reading…" : "✎ Ask the local model"}</button>
        </div>
        {note && <p className="mx-meta">{note}</p>}
      </Card>
      {items.length > 0 && (
        <Card title={`Found (${chosen} of ${items.length} ticked)`}>
          <div className="bi-acts">
            <button type="button" className="loki-chipbtn" onClick={() => setItems(items.map((i) => ({ ...i, on: true })))}>Tick all</button>
            <button type="button" className="loki-chipbtn" onClick={() => setItems(items.map((i) => ({ ...i, on: false })))}>Untick all</button>
            <button type="button" className="loki-chipbtn" onClick={() => { setItems([]); setNote(""); }}>Clear list</button>
          </div>
          {items.map((it, i) => (
            <div key={i} className={`rf-item ${it.on ? "" : "off"}`}>
              <input type="checkbox" checked={it.on} aria-label={`Add ${it.title}`} onChange={(e) => edit(i, { on: e.target.checked })} />
              <div className="rf-item-body">
                <input type="text" value={it.title} aria-label="Title" onChange={(e) => edit(i, { title: e.target.value })} />
                <div className="rf-sched">
                  <input type="date" value={it.date} aria-label="Date" onChange={(e) => edit(i, { date: e.target.value })} />
                  <input type="text" value={it.start} aria-label="Start" placeholder="Start" onChange={(e) => edit(i, { start: e.target.value })} />
                  <input type="text" value={it.end} aria-label="End" placeholder="End" onChange={(e) => edit(i, { end: e.target.value })} />
                  <input type="text" value={it.place} aria-label="Place" placeholder="Place" onChange={(e) => edit(i, { place: e.target.value })} />
                </div>
                {(it.why || it.until) && <small className="mx-meta">{[it.why, it.until].filter(Boolean).join(" · ")}</small>}
              </div>
            </div>
          ))}
        </Card>
      )}
      <SaveBar label={`Add ${chosen} to Upcoming Events`} busy={a.busy} disabled={chosen === 0} err={a.err} done={a.done}
        onSave={() => void a.run("apply", { items }).then((r) => { if (r) setItems((cur) => cur.map((i) => (i.on ? { ...i, on: false, why: "added" } : i))); })}
        note="Existing calendar lines are never changed. Meeting links and attendee lists are dropped." />
    </Page>
  );
}
