import { useCallback, useEffect, useRef, useState } from "react";
import packTemplates from "./packTemplates.json";
import { Markdown } from "../../Blocks";
import { navigate } from "../../router";
import { meetingApi, saveMeetingToVault, startMeeting, stopMeeting, useMeetingRecorder } from "./meetingRecorder";

/** Meeting assistant (the meeting worker, Mimir, behind Loki). Record a meeting against a scenario pack; the talk turns into
 *  clean live notes; Ask AI answers from the pack and the meeting so far. The raw transcript stays hidden behind a button
 *  that shows how far transcription has got. No wake phrase: asking is always a button. */

type Pack = { id: number; name: string; purpose: string; deliverables: string; agenda: string; glossary: string; engine: string; docs?: number };
type Doc = { id: number; name: string; status: string; note: string; summary: string; chunks: number };
type Session = { id: number; pack_id: number; title: string; vocab?: string; started: number; ended: number | null; pack_name?: string; last_t1?: number; pending?: number };
type Seg = { seq: number; t0: number; t1: number; text: string };
type Notes = { topic: string; summary: string[]; decisions: string[]; actions: { what: string; owner: string }[]; numbers: string[]; questions: string[] };
type Source = { doc: string; locator: string; text?: string; score?: number };
type QA = { id?: number; question: string; answer: string; sources: Source[]; upto: number | string; model: string; calc?: unknown; calc_result?: string; pending?: boolean };

const j = async <T,>(path: string, init?: RequestInit): Promise<T> => (await meetingApi(path, init)).json();
const json = (body: unknown, method = "POST"): RequestInit => ({ method, headers: { "Content-Type": "application/json" }, body: JSON.stringify(body) });
const mmss = (t: number) => { t = Math.max(0, Math.floor(t)); return t >= 3600 ? `${Math.floor(t / 3600)}:${String(Math.floor((t % 3600) / 60)).padStart(2, "0")}:${String(t % 60).padStart(2, "0")}` : `${Math.floor(t / 60)}:${String(t % 60).padStart(2, "0")}`; };
const clock = (ms: number) => new Date(ms).toLocaleTimeString([], { hour: "2-digit", minute: "2-digit", hour12: false });
const day = (s: number) => new Date(s * 1000).toLocaleString([], { month: "short", day: "numeric", hour: "2-digit", minute: "2-digit", hour12: false });

async function download(path: string, name: string) {
  const res = await meetingApi(path);
  const blob = await res.blob();
  const a = document.createElement("a");
  a.href = URL.createObjectURL(blob);
  a.download = /filename="([^"]+)"/.exec(res.headers.get("content-disposition") ?? "")?.[1] ?? name;
  a.click();
  setTimeout(() => URL.revokeObjectURL(a.href), 5000);
  return a.download;
}

export default function MeetingPage({ sessionId }: { sessionId?: number }) {
  const rec = useMeetingRecorder();
  const [packs, setPacks] = useState<Pack[]>([]);
  const [sessions, setSessions] = useState<Session[]>([]);
  const [showAll, setShowAll] = useState(false);
  const [packId, setPackId] = useState<number | null>(null);
  const [title, setTitle] = useState("");
  const [vocab, setVocab] = useState<string | null>(null);
  useEffect(() => {
    if (!packId) return;
    setVocab(null);
    j<{ vocab: string }>(`packs/${packId}/vocab`).then((r) => setVocab(r.vocab)).catch(() => setVocab(""));
  }, [packId]);
  const [drawer, setDrawer] = useState(false);
  const [err, setErr] = useState<string | null>(null);
  const [busy, setBusy] = useState(false);
  const sid = sessionId ?? null;
  const zipRef = useRef<HTMLInputElement>(null);
  const [note, setNote] = useState<string | null>(null);
  const importZip = async (f: File) => {
    setErr(null);
    setNote(`Importing ${f.name}…`);
    try {
      const fd = new FormData();
      fd.append("file", f, f.name);
      const r = await j<{ id: number; name: string; updated: boolean; added: unknown[]; skipped: unknown[]; warnings: string[] }>("packs/import", { method: "POST", body: fd });
      setPackId(r.id);
      setNote(`${r.updated ? "Updated" : "Created"} "${r.name}": ${r.added.length} file(s) added${r.skipped.length ? `, ${r.skipped.length} skipped` : ""}. Reading and tagging continue in the background.${r.warnings?.length ? ` ${r.warnings.join(" ")}` : ""}`);
      loadLists();
    } catch (e) {
      setNote(null);
      setErr(`Import failed: ${String(e).slice(0, 300)}`);
    }
  };

  const loadLists = useCallback(() => {
    j<Pack[]>("packs").then((p) => { setPacks(p); setPackId((cur) => cur ?? p[0]?.id ?? null); }).catch((e) => setErr(String(e)));
    j<Session[]>("sessions").then(setSessions).catch(() => {});
  }, []);
  useEffect(loadLists, [loadLists]);

  const start = async () => {
    if (!packId) return;
    setBusy(true);
    setErr(null);
    try {
      const id = await startMeeting(packId, title.trim() || `Meeting ${new Date().toLocaleDateString()}`, vocab ?? undefined);
      if (id) navigate(`/meeting/${id}`);
    } catch (e) {
      setErr(/Permission|NotAllowed/i.test(String(e)) ? "Loki needs microphone access to record. Allow it in the browser and try again." : String(e));
    } finally {
      setBusy(false);
    }
  };

  return (
    <div className="mt">
      <header className="mt-head">
        <div>
          <h1>Meeting assistant</h1>
          <p className="mt-sub">Records the room, keeps clean notes, answers from your scenario pack. Nothing listens for a wake phrase; you ask with the button.</p>
        </div>
        <button type="button" className="mt-btn" onClick={() => setDrawer(true)}>Scenario packs</button>
      </header>
      {err && <p className="mt-err" role="alert">{err}</p>}
      {note && <p className="mt-dim" role="status">{note}</p>}
      <input ref={zipRef} type="file" accept=".zip,application/zip" hidden onChange={(e) => { const f = e.currentTarget.files?.[0]; if (f) void importZip(f); e.currentTarget.value = ""; }} />

      {sid === null ? (
        <>
          <section className="mt-card mt-start">
            <h3>New meeting</h3>
            <label>Scenario pack
              <select value={packId ?? ""} onChange={(e) => setPackId(Number(e.currentTarget.value))}>
                {packs.map((p) => <option key={p.id} value={p.id}>{p.name}</option>)}
              </select>
              <button type="button" className="mt-link mt-import" onClick={() => zipRef.current?.click()} title="One .zip: pack.json plus the documents. A pack with the same name is updated.">Import a pack (.zip)</button>
            </label>
            <label>Title
              <input value={title} onChange={(e) => setTitle(e.currentTarget.value)} placeholder="e.g. COA 2 wargame, turn 3" />
            </label>
            {rec.recording ? (
              <button type="button" className="mt-btn mt-rec on" onClick={() => rec.sessionId && navigate(`/meeting/${rec.sessionId}`)}>● Recording — open it</button>
            ) : (
              <button type="button" className="mt-btn mt-rec" disabled={!packId || busy} onClick={start}>● Record</button>
            )}
            <details className="mt-vocab">
              <summary>Vocabulary hint{vocab ? ` · ${vocab.split(",").length} terms` : ""}</summary>
              <VocabBox value={vocab ?? ""} onChange={setVocab} />
            </details>
          </section>
          <section className="mt-card">
            <h3>Past meetings</h3>
            {sessions.length ? (
              <ul className="mt-sessions">
                {sessions.slice(0, showAll ? undefined : 5).map((s) => (
                  <li key={s.id}>
                    <button type="button" className="mt-link" onClick={() => navigate(`/meeting/${s.id}`)}>{s.title}</button>
                    <small>{day(s.started)}{s.ended ? "" : " · open"}</small>
                    <button type="button" className="mt-x" title="Delete this meeting" aria-label={`Delete ${s.title}`} disabled={rec.sessionId === s.id && rec.recording}
                      onClick={() => { if (confirm(`Delete "${s.title}" with its audio, notes and answers?`)) void meetingApi(`sessions/${s.id}`, { method: "DELETE" }).then(loadLists); }}>×</button>
                  </li>
                ))}
              </ul>
            ) : <p className="mt-dim">No meetings yet.</p>}
            {sessions.length > 5 && (
              <button type="button" className="loki-chipbtn" onClick={() => setShowAll((v) => !v)}>{showAll ? "Show fewer" : `Show all ${sessions.length}`}</button>
            )}
          </section>
        </>
      ) : (
        <SessionView sid={sid} />
      )}

      {drawer && <PackDrawer packs={packs} onClose={() => { setDrawer(false); loadLists(); }} />}
    </div>
  );
}

function SessionView({ sid }: { sid: number }) {
  const rec = useMeetingRecorder();
  const live = rec.recording && rec.sessionId === sid;
  const [s, setS] = useState<Session | null>(null);
  const [notes, setNotes] = useState<Notes | null>(null);
  const [exporting, setExporting] = useState(false);
  const [dl, setDl] = useState<{ ok: boolean; text: string } | null>(null);
  const [segs, setSegs] = useState<Seg[]>([]);
  const [qa, setQa] = useState<QA[]>([]);
  const [showTx, setShowTx] = useState(false);
  const [q, setQ] = useState("");
  const [model, setModel] = useState("sonnet");
  const [calc, setCalc] = useState("auto");
  const [now, setNow] = useState(Date.now());
  const [err, setErr] = useState<string | null>(null);
  const lastSeq = useRef(-1);

  useEffect(() => {
    lastSeq.current = -1;
    setSegs([]);
    j<QA[]>(`sessions/${sid}/qa`).then((r) => setQa(r.reverse())).catch(() => {});
  }, [sid]);

  useEffect(() => {
    let stop = false;
    const tick = async () => {
      try {
        const [ss, n, more] = await Promise.all([
          j<Session>(`sessions/${sid}`),
          j<{ notes: Notes }>(`sessions/${sid}/notes`),
          j<Seg[]>(`sessions/${sid}/segments?after=${lastSeq.current}`),
        ]);
        if (stop) return;
        setS(ss);
        setNotes(n.notes);
        if (more.length) {
          lastSeq.current = more[more.length - 1].seq;
          setSegs((cur) => [...cur, ...more]);
        }
      } catch (e) {
        if (!stop) setErr(String(e));
      }
    };
    void tick();
    const t = window.setInterval(tick, live ? 8000 : 30000);
    const c = window.setInterval(() => setNow(Date.now()), 15000);
    return () => { stop = true; window.clearInterval(t); window.clearInterval(c); };
  }, [sid, live]);

  const ask = async () => {
    const question = q.trim();
    if (!question) return;
    setQ("");
    const pending: QA = { question, answer: "", sources: [], upto: "", model, pending: true };
    setQa((cur) => [pending, ...cur]);
    try {
      const r = await j<QA>(`sessions/${sid}/ask`, json({ question, model, calc }));
      setQa((cur) => cur.map((x) => (x === pending ? { ...r, question, model } : x)));
    } catch (e) {
      setQa((cur) => cur.map((x) => (x === pending ? { ...x, pending: false, answer: `_Couldn't answer: ${String(e).slice(0, 200)}_` } : x)));
    }
  };

  const vault = rec.vault?.sid === sid ? rec.vault : null;
  const saving = vault?.phase === "saving";
  const exportFile = () => {
    setExporting(true);
    setDl(null);
    download(`sessions/${sid}/export`, `${s?.title ?? "meeting"}.md`)
      .then((name) => setDl({ ok: true, text: `Downloaded ${name} to this device's downloads.` }))
      .catch((e) => setDl({ ok: false, text: `Download failed: ${e instanceof Error ? e.message : String(e)}` }))
      .finally(() => setExporting(false));
  };

  const startedMs = (s?.started ?? 0) * 1000;
  const lastT1 = s?.last_t1 ?? 0;
  const lastClock = lastT1 ? clock(startedMs + lastT1 * 1000) : "—";
  const n = notes;
  const empty = !n || (!n.topic && !n.summary.length && !n.decisions.length && !n.actions.length && !n.numbers.length && !n.questions.length);

  return (
    <div className="mt-session">
      <div className="mt-bar">
        <button type="button" className="mt-link" onClick={() => navigate("/meeting")}>‹ Meetings</button>
        <h2>{s?.title ?? "…"} <small>{s?.pack_name}</small></h2>
        <div className="mt-bar-actions">
          {live ? (
            <>
              <span className="mt-live">● {mmss((now - rec.startedAt) / 1000)}</span>
              <button type="button" className="mt-btn mt-stop" onClick={() => void stopMeeting()}>Stop</button>
            </>
          ) : s && !s.ended ? <span className="mt-dim">Not recording</span> : null}
          <button type="button" className="mt-btn" disabled={saving} onClick={() => void saveMeetingToVault(sid)}>{saving ? "Saving…" : "Save to vault"}</button>
          <button type="button" className="mt-btn" disabled={exporting} onClick={exportFile}>{exporting ? "Preparing…" : "Download"}</button>
          {s?.ended && <button type="button" className="mt-btn" onClick={() => void download(`sessions/${sid}/audio`, `meeting-${sid}.opus`)}>Audio</button>}
        </div>
      </div>
      {(err || rec.error) && live && <p className="mt-err" role="alert">{rec.error ?? err}</p>}
      {vault && vault.phase !== "saving" && (
        <p className={vault.phase === "saved" ? "mt-ok" : "mt-err"} role={vault.phase === "saved" ? "status" : "alert"}>
          {vault.phase === "saved"
            ? `Saved to the vault: ${vault.path}${vault.status === "in progress" ? " (still recording; save again after Stop for the final copy)" : ""}`
            : `Couldn't save to the vault: ${vault.error}`}
        </p>
      )}
      {saving && <p className="mt-dim" role="status">Saving to the vault… this can take up to a minute while a meeting is recording.</p>}
      {dl && <p className={dl.ok ? "mt-ok" : "mt-err"} role="status">{dl.text}</p>}
      {s && <SessionVocab sid={sid} initial={s.vocab ?? ""} />}

      <div className="mt-grid">
        <section className="mt-card mt-notes" aria-live="polite">
          <header>
            <h3>Live notes</h3>
            <button type="button" className={`mt-tx-btn${showTx ? " on" : ""}`} aria-expanded={showTx} onClick={() => setShowTx(!showTx)}
              title="Last processed chunk / now. Open the raw machine transcript.">
              Transcript · {lastClock} / {clock(now)}
            </button>
          </header>
          {showTx && (
            <div className="mt-tx">
              {segs.filter((x) => x.text).map((x) => <p key={x.seq}><time>{mmss(x.t0)}</time> {x.text}</p>)}
              {!segs.some((x) => x.text) && <p className="mt-dim">Nothing transcribed yet.</p>}
            </div>
          )}
          {empty ? (
            <p className="mt-dim">{live ? "Notes appear about a minute in, then update every minute or so." : "No notes for this meeting."}</p>
          ) : (
            <div className="mt-notes-body">
              {n!.topic && <p className="mt-topic"><b>Now:</b> {n!.topic}</p>}
              <NoteList title="Summary" items={n!.summary} />
              <NoteList title="Decisions" items={n!.decisions} />
              <NoteList title="Actions" items={n!.actions.map((a) => (a.owner ? `${a.what} — ${a.owner}` : a.what))} />
              <NoteList title="Numbers" items={n!.numbers} />
              <NoteList title="Open questions" items={n!.questions} />
            </div>
          )}
        </section>

        <section className="mt-card mt-ask">
          <h3>Ask AI</h3>
          <textarea rows={3} value={q} onChange={(e) => setQ(e.currentTarget.value)} placeholder="Ask about the pack or what's been said…"
            onKeyDown={(e) => { if (e.key === "Enter" && (e.ctrlKey || e.metaKey)) { e.preventDefault(); void ask(); } }} />
          <div className="mt-ask-row">
            <label>Model
              <select value={model} onChange={(e) => setModel(e.currentTarget.value)}>
                <option value="sonnet">Sonnet</option><option value="opus">Opus</option><option value="haiku">Haiku</option>
              </select>
            </label>
            <label title="Run the scenario pack's wargame engine for numbers: Auto when the question asks for them.">Calc
              <select value={calc} onChange={(e) => setCalc(e.currentTarget.value)}>
                <option value="auto">Auto</option><option value="on">Always</option><option value="off">Off</option>
              </select>
            </label>
            <button type="button" className="mt-btn mt-askbtn" disabled={!q.trim()} onClick={() => void ask()}>Ask AI</button>
          </div>
          <div className="mt-answers">
            {qa.map((x, i) => (
              <article key={x.id ?? `p${i}`} className="mt-answer">
                <p className="mt-q">{x.question} {x.upto !== "" && <small>· up to {typeof x.upto === "number" ? mmss(x.upto) : x.upto} · {x.model}</small>}</p>
                {x.pending ? <p className="mt-dim">Thinking… (waits for the chunk in flight; an engine run takes longer)</p> : <Markdown text={x.answer} />}
                {x.calc_result && (
                  <details className="mt-more"><summary>Engine run</summary><pre>{x.calc_result}</pre>{x.calc != null && <pre>{JSON.stringify(x.calc, null, 2)}</pre>}</details>
                )}
                {x.sources?.length > 0 && (
                  <details className="mt-more">
                    <summary>Sources ({x.sources.length})</summary>
                    <ol>{x.sources.map((src, k) => <li key={k}><b>S{k + 1}</b> {src.doc} — {src.locator}</li>)}</ol>
                  </details>
                )}
              </article>
            ))}
          </div>
        </section>
      </div>
    </div>
  );
}

function VocabBox({ value, onChange }: { value: string; onChange: (v: string) => void }) {
  return (
    <>
      <p className="mt-dim">Names and terms the speech-to-text should expect, comma-separated. Suggested from the pack's glossary and tags; trim it to what this meeting will use (shorter works better, about 800 characters at most).</p>
      <textarea rows={4} maxLength={800} value={value} onChange={(e) => onChange(e.currentTarget.value)} />
      <small className="mt-dim">{value.length}/800</small>
    </>
  );
}

/** The meeting's vocabulary hint, editable while it records: the next chunk uses the saved text. */
function SessionVocab({ sid, initial }: { sid: number; initial: string }) {
  const [v, setV] = useState(initial);
  const [saved, setSaved] = useState(initial);
  useEffect(() => { setV(initial); setSaved(initial); }, [sid, initial]);
  const save = () => void meetingApi(`sessions/${sid}/vocab`, json({ vocab: v }, "PUT")).then(() => setSaved(v.trim()));
  return (
    <details className="mt-vocab mt-card">
      <summary>Vocabulary hint{saved ? ` · ${saved.split(",").length} terms` : " · none"}</summary>
      <VocabBox value={v} onChange={setV} />
      <button type="button" className="mt-btn" disabled={v.trim() === saved} onClick={save}>Save (applies from the next chunk)</button>
    </details>
  );
}

function NoteList({ title, items }: { title: string; items: string[] }) {
  if (!items.length) return null;
  return (
    <div className="mt-nl">
      <h4>{title}</h4>
      <ul>{items.map((t, i) => <li key={i}>{t}</li>)}</ul>
    </div>
  );
}

function PackDrawer({ packs, onClose }: { packs: Pack[]; onClose: () => void }) {
  const [id, setId] = useState<number | null>(packs[0]?.id ?? null);
  const [form, setForm] = useState<Pack | null>(null);
  const [docs, setDocs] = useState<Doc[]>([]);
  const [engines, setEngines] = useState<string[]>([]);
  const [msg, setMsg] = useState<string | null>(null);
  const files = useRef<HTMLInputElement>(null);

  const load = useCallback(() => {
    if (id === null) { setForm({ id: 0, name: "", purpose: "", deliverables: "", agenda: "", glossary: "", engine: "" }); setDocs([]); return; }
    j<Pack & { documents: Doc[] }>(`packs/${id}`).then((p) => { setForm(p); setDocs(p.documents); }).catch((e) => setMsg(String(e)));
  }, [id]);
  useEffect(load, [load]);
  useEffect(() => { j<string[]>("engines").then(setEngines).catch(() => {}); }, []);
  useEffect(() => {
    if (!docs.some((d) => !["ready", "failed", "empty"].includes(d.status))) return;
    const t = window.setInterval(load, 5000);
    return () => window.clearInterval(t);
  }, [docs, load]);

  const save = async () => {
    if (!form?.name.trim()) return setMsg("Give the pack a name.");
    const body = { name: form.name, purpose: form.purpose, deliverables: form.deliverables, agenda: form.agenda, glossary: form.glossary, engine: form.engine };
    if (id === null) { const r = await j<{ id: number }>("packs", json(body)); setId(r.id); }
    else await meetingApi(`packs/${id}`, json(body, "PUT"));
    setMsg("Saved.");
  };
  const upload = async (list: FileList) => {
    if (id === null) return setMsg("Save the pack first.");
    const fd = new FormData();
    Array.from(list).forEach((f) => fd.append("files", f, f.name));
    setMsg(`Uploading ${list.length} file(s)…`);
    await meetingApi(`packs/${id}/files`, { method: "POST", body: fd });
    setMsg("Uploaded. Reading and tagging runs in the background.");
    load();
  };
  const field = (k: keyof Pack, label: string, rows = 2, hint = "") => (
    <label>{label}{hint && <small> — {hint}</small>}
      <textarea rows={rows} value={String(form?.[k] ?? "")} onChange={(e) => setForm((f) => (f ? { ...f, [k]: e.currentTarget.value } : f))} />
    </label>
  );

  return (
    <div className="mt-drawer-wrap" onClick={onClose}>
      <aside className="mt-drawer" role="dialog" aria-label="Scenario packs" onClick={(e) => e.stopPropagation()}>
        <header>
          <h3>Scenario packs</h3>
          <button type="button" className="mt-x" aria-label="Close" onClick={onClose}>×</button>
        </header>
        <div className="mt-pack-pick">
          <select value={id ?? "new"} onChange={(e) => setId(e.currentTarget.value === "new" ? null : Number(e.currentTarget.value))}>
            {packs.map((p) => <option key={p.id} value={p.id}>{p.name} ({p.docs ?? 0} files)</option>)}
            <option value="new">+ New pack</option>
          </select>
        </div>
        {msg && <p className="mt-dim">{msg}</p>}
        {id === null && (
          <div className="mt-templates">
            <small>Start from a template, then change anything and save. Add the documents after saving.</small>
            <div>{PACK_TEMPLATES.map((t) => (
              <button type="button" key={t.name} className="mt-link" onClick={() => { setForm({ id: 0, ...t }); setMsg(`Filled in from “${t.name}”. Change anything, then Save pack.`); }}>{t.name}</button>
            ))}</div>
          </div>
        )}
        {form && (
          <div className="mt-pack-form">
            <label>Name<input value={form.name} onChange={(e) => setForm({ ...form, name: e.currentTarget.value })} /></label>
            {field("purpose", "Purpose")}
            {field("deliverables", "Deliverables")}
            {field("agenda", "Agenda", 3)}
            {field("glossary", "Glossary", 4, "one per line: Correct term: mishearing, mishearing")}
            <label>Calc engine
              <select value={form.engine} onChange={(e) => setForm({ ...form, engine: e.currentTarget.value })}>
                <option value="">None</option>
                {engines.map((e) => <option key={e} value={e}>{e}</option>)}
              </select>
            </label>
            <button type="button" className="mt-btn" onClick={() => void save().catch((e) => setMsg(String(e)))}>Save pack</button>
            <h4>Files</h4>
            <input ref={files} type="file" multiple hidden onChange={(e) => { if (e.currentTarget.files) void upload(e.currentTarget.files).catch((er) => setMsg(String(er))); e.currentTarget.value = ""; }} />
            <button type="button" className="mt-btn" disabled={id === null} onClick={() => files.current?.click()}>Add files</button>
            <ul className="mt-docs">
              {docs.map((d) => (
                <li key={d.id}>
                  <span><b>{d.name}</b><small className={`mt-st mt-st-${d.status}`}>{d.status}{d.note ? ` · ${d.note}` : ""}</small></span>
                  <button type="button" className="mt-x" aria-label={`Remove ${d.name}`} onClick={() => { if (confirm(`Remove ${d.name} from the pack?`)) void meetingApi(`docs/${d.id}`, { method: "DELETE" }).then(load); }}>×</button>
                </li>
              ))}
            </ul>
          </div>
        )}
      </aside>
    </div>
  );
}

/** Ready-made packs for common meetings; picking one fills in the New pack form (packTemplates.json). */
const PACK_TEMPLATES: Omit<Pack, "id">[] = packTemplates;

/** A small pill on every other page while a meeting is recording: the elapsed time, and a tap back to it. */
export function MeetingPill({ onMeetingPage }: { onMeetingPage: boolean }) {
  const rec = useMeetingRecorder();
  const [now, setNow] = useState(Date.now());
  useEffect(() => {
    if (!rec.recording) return;
    const t = window.setInterval(() => setNow(Date.now()), 1000);
    return () => window.clearInterval(t);
  }, [rec.recording]);
  if (!rec.recording || onMeetingPage) return null;
  return (
    <button type="button" className={`mt-pill${rec.error ? " warn" : ""}`} onClick={() => navigate(`/meeting/${rec.sessionId}`)} title={rec.error ?? "Recording a meeting: open it"}>
      {rec.error ? "⚠ Audio problem" : "●"} {mmss((now - rec.startedAt) / 1000)} · {rec.title}
    </button>
  );
}
