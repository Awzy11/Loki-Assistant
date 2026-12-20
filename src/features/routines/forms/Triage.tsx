import { useState } from "react";
import { navigate } from "../../../router";
import { Card, forget, Loading, Page, plain, SaveBar, signature, useAction, useDraft, useForm } from "./common";
import Matrix, { EISENHOWER, GAIN } from "./Matrix";

type Item = { path: string; title: string; area: string; tags: string[]; excerpt: string; estimate: string; next_action: string; empty: boolean; stale: boolean; last: string; quadrant: string; gain: string; action: string; also_note: boolean; note: string };
type Data = { items: Item[]; destinations?: { value: string; label: string }[]; areas?: string[]; in_sprint?: string[]; stale_days?: number };
type Suggestion = { path: string; quadrant: string; gain: string; why: string };
type Kind = "inbox" | "backlog";

function Board({ kind, data, reload }: { kind: Kind; data: Data; reload: () => void }) {
  const key = `triage-${kind}`;
  const [items, set] = useDraft<Item[]>(key, () => data.items, signature(data.items.map((i) => [i.path, i.excerpt, i.quadrant, i.gain])));
  const a = useAction(kind);
  const [area, setArea] = useState("All");
  const [why, setWhy] = useState<Record<string, Suggestion>>({});
  const edit = (path: string, patch: Partial<Item>) => set((cur) => cur.map((x) => (x.path === path ? { ...x, ...patch } : x)));
  const shown = items.filter((i) => area === "All" || i.area === area);
  const closing = (i: Item) => (kind === "inbox" ? i.action === "delete" : ["delete", "done", "superseded", "dropped"].includes(i.action));
  // In the inbox only action notes (and untagged ones) go on the matrices.
  const onMatrix = shown.filter((i) => !i.empty && !closing(i) && (kind === "backlog" || !i.tags.includes("knowledge") || i.tags.includes("action")));
  const suggestedFor = (i: Item, k: "quadrant" | "gain") => !!why[i.path] && why[i.path][k] === i[k] && !!i[k];
  const suggest = async () => {
    const want = onMatrix.filter((i) => !i.quadrant || !i.gain);
    const r = await a.run<{ suggestions: Suggestion[] }>("suggest", { items: want });
    if (!r) return;
    setWhy(Object.fromEntries(r.suggestions.map((s) => [s.path, s])));
    set((cur) => cur.map((i) => { const s = r.suggestions.find((x) => x.path === i.path); return s ? { ...i, quadrant: i.quadrant || s.quadrant, gain: i.gain || s.gain } : i; }));
  };
  const apply = () => {
    const touched = kind === "inbox" ? items.filter((i) => i.action !== "leave") : items.filter((i) => closing(i));
    const placed = kind === "backlog" ? items.filter((i) => { const o = data.items.find((x) => x.path === i.path); return o && (o.quadrant !== i.quadrant || o.gain !== i.gain); }) : [];
    if (touched.length) {
      const lines = touched.map((i) => `${i.title} → ${data.destinations?.find((d) => d.value === i.action)?.label ?? i.action}`);
      if (!window.confirm(`This moves, closes or deletes ${touched.length} note(s):\n\n• ${lines.slice(0, 25).join("\n• ")}${lines.length > 25 ? `\n• …and ${lines.length - 25} more` : ""}`)) return;
    } else if (!placed.length) {
      a.setErr("Nothing has changed yet.");
      return;
    }
    void a.run("apply", { items }).then((r) => { if (r) { forget(key); reload(); } });
  };
  const sprintGap = kind === "backlog" ? shown.filter((i) => i.quadrant === "Q1" && !closing(i) && !(data.in_sprint ?? []).includes(i.path)) : [];
  const title = kind === "inbox" ? "Inbox triage" : "Backlog triage";
  return (
    <Page title={title} command={`/${kind}-triage`} wide extra={<>
      {kind === "backlog" && <select aria-label="Area" value={area} onChange={(e) => setArea(e.target.value)}>{["All", ...(data.areas ?? [])].map((x) => <option key={x}>{x}</option>)}</select>}
      <button type="button" className="loki-chipbtn" onClick={() => navigate(`/routine/${kind === "inbox" ? "backlog" : "inbox"}`)}>{kind === "inbox" ? "Backlog" : "Inbox"} triage</button>
    </>}>
      {items.length === 0 && <Card><p>The {kind} is empty.</p></Card>}
      {onMatrix.length > 0 && (
        <>
          <div className="bi-acts"><button type="button" className="loki-chipbtn" disabled={a.busy !== "" || !onMatrix.some((i) => !i.quadrant || !i.gain)} onClick={() => void suggest()}>{a.busy === "suggest" ? "Thinking… (this can take a minute)" : "✎ Suggest places for unplaced items (local model)"}</button><small className="mx-meta">Suggestions have a dashed outline. Move anything you disagree with.</small></div>
          <Matrix title="1. Should I do it? (Eisenhower)" columns={["Urgent", "Not urgent"]} rows={["Important", "Not important"]} quads={EISENHOWER}
            chips={onMatrix.map((i) => ({ id: i.path, label: i.title, at: i.quadrant, suggested: suggestedFor(i, "quadrant"), flag: i.stale }))} onPlace={(id, quadrant) => edit(id, { quadrant })} />
          <Matrix title="2. How does it get done? (GAIN)" columns={["Easy for computers", "Hard for computers"]} rows={["Easy for humans", "Hard for humans"]} quads={GAIN}
            chips={onMatrix.filter((i) => i.quadrant !== "Q4").map((i) => ({ id: i.path, label: i.title, at: i.gain, suggested: suggestedFor(i, "gain") }))} onPlace={(id, gain) => edit(id, { gain })} />
        </>
      )}
      {sprintGap.length > 0 && <Card title="Q1 and not in this week's sprint"><p>{sprintGap.map((i) => i.title).join(" · ")}</p></Card>}
      {shown.length > 0 && (
        <Card title={kind === "inbox" ? "3. Where does each go?" : "3. Keep or close?"}>
          {shown.map((i) => (
            <div key={i.path} className={`rf-item ${closing(i) ? "off" : ""}`}>
              <div className="rf-item-body">
                <div className="rf-line">
                  <b>{i.title}</b>
                  <small className="mx-meta">{[i.area, i.quadrant, i.gain, i.stale ? `quiet since ${i.last}` : "", i.empty ? "empty" : "", ...i.tags.filter((t) => t !== "action")].filter(Boolean).join(" · ")}</small>
                </div>
                {why[i.path]?.why && <small className="mx-meta">Model: {why[i.path].why}</small>}
                {i.excerpt && <details><summary>Read</summary><p className="rf-pre">{plain(i.excerpt)}</p></details>}
                <div className="rf-line">
                  {kind === "inbox" ? (
                    <select aria-label={`Destination for ${i.title}`} value={i.action} onChange={(e) => edit(i.path, { action: e.target.value })}>
                      <option value="leave">Leave in inbox</option>
                      <option value="delete">Delete</option>
                      {(data.destinations ?? []).map((d) => <option key={d.value} value={d.value}>{d.label}</option>)}
                    </select>
                  ) : (
                    <select aria-label={`Action for ${i.title}`} value={i.action} onChange={(e) => edit(i.path, { action: e.target.value })}>
                      <option value="keep">Keep</option>
                      <option value="done">Archive: done</option>
                      <option value="superseded">Archive: superseded</option>
                      <option value="dropped">Archive: dropped</option>
                      <option value="delete">Delete</option>
                    </select>
                  )}
                  {kind === "inbox" && i.action.startsWith("backlog:") && (
                    <>
                      <input type="text" className="rf-short" value={i.estimate} placeholder="Estimate" aria-label="Estimate" onChange={(e) => edit(i.path, { estimate: e.target.value })} />
                      <input type="text" value={i.next_action} placeholder="First step (optional)" aria-label="First step" onChange={(e) => edit(i.path, { next_action: e.target.value })} />
                      <label className="rf-row"><input type="checkbox" checked={i.also_note} onChange={(e) => edit(i.path, { also_note: e.target.checked })} /> Also keep as a note</label>
                    </>
                  )}
                  {kind === "backlog" && ["done", "superseded", "dropped"].includes(i.action) && <input type="text" value={i.note} placeholder="Why (optional)" aria-label="Why" onChange={(e) => edit(i.path, { note: e.target.value })} />}
                </div>
              </div>
            </div>
          ))}
        </Card>
      )}
      <SaveBar label={kind === "inbox" ? "File them" : "Save triage"} busy={a.busy} err={a.err} done={a.done} onSave={apply} note="You'll be asked to confirm anything that moves or deletes a note." />
    </Page>
  );
}

export function Triage({ kind }: { kind: Kind }) {
  const f = useForm<Data>(kind);
  const title = kind === "inbox" ? "Inbox triage" : "Backlog triage";
  return f.data ? <Board kind={kind} data={f.data} reload={f.reload} /> : <Loading title={title} err={f.err} />;
}
