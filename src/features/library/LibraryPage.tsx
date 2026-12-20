import { useEffect, useMemo, useState } from "react";
import { Markdown } from "../../Blocks";
import { RailIcon } from "../../Rail";
import { navigate } from "../../router";
import { libraryList, libraryNote, notePdf, notesFind, type LibGroup } from "../../transport";

const obsidianUrl = (p: string) => "obsidian://open?vault=Obsidian%20Vault&file=" + encodeURIComponent(p.replace(/\.md$/, ""));
const wikilink = (p: string) => `[[${p.replace(/\.md$/, "")}]]`;

/** Splits front matter (shown as chips) from the body. */
function split(md: string): { meta: [string, string][]; body: string } {
  const m = md.match(/^---\n([\s\S]*?)\n---\n?/);
  if (!m) return { meta: [], body: md };
  const meta: [string, string][] = [];
  let key = "";
  for (const line of m[1].split("\n")) {
    const kv = line.match(/^([\w-]+):\s*(.*)$/);
    if (kv) { key = kv[1]; if (kv[2]) meta.push([key, kv[2].replace(/^"|"$/g, "")]); }
    else if (key === "tags" && /^\s+-\s+/.test(line)) meta.push(["tag", line.replace(/^\s+-\s+/, "")]);
  }
  return { meta, body: md.slice(m[0].length) };
}

/** `/library` — transcripts and source notes from the vault: folders on the left, the note on the right (stacked on a phone). */
export default function LibraryPage({ path, onAsk }: { path?: string; onAsk: (prompt: string) => void }) {
  const [groups, setGroups] = useState<LibGroup[] | null>(null);
  const [err, setErr] = useState("");
  const [q, setQ] = useState("");
  const [hits, setHits] = useState<string[] | null>(null);
  const [open, setOpen] = useState<Record<string, boolean>>({ "71 - Transcripts": true });
  const [text, setText] = useState<string | null>(null);
  const [busy, setBusy] = useState("");

  useEffect(() => { libraryList().then(setGroups).catch((e) => setErr(String(e))); }, []);
  useEffect(() => {
    if (!path) { setText(null); return; }
    setText(null);
    libraryNote(path).then(setText).catch((e) => setText(`*Couldn't open this note: ${String(e)}*`));
  }, [path]);
  // Title filter is instant; two or more words also search the notes' text.
  useEffect(() => {
    if (q.trim().length < 3) { setHits(null); return; }
    const t = setTimeout(() => {
      notesFind(q).then((p) => setHits(p.filter((x) => x.startsWith("70 - Sources/") || x.startsWith("71 - Transcripts/")))).catch(() => setHits(null));
    }, 350);
    return () => clearTimeout(t);
  }, [q]);

  const ql = q.trim().toLowerCase();
  const shown = useMemo(() => (groups ?? []).map((g) => ({ ...g, notes: ql ? g.notes.filter((n) => n.title.toLowerCase().includes(ql) || (n.date ?? "").includes(ql)) : g.notes })).filter((g) => !ql || g.notes.length), [groups, ql]);
  const total = (groups ?? []).reduce((n, g) => n + g.notes.length, 0);
  const sections = [...new Set(shown.map((g) => g.section))];
  const doc = text !== null ? split(text) : null;
  const title = path?.split("/").pop()?.replace(/\.md$/, "") ?? "";

  async function pdf() {
    if (!path) return;
    setBusy("pdf");
    try { await notePdf(path); } catch (e) { alert(String(e)); }
    setBusy("");
  }

  return (
    <div className={`lib ${path ? "reading" : ""}`}>
      <aside className="lib-side panel">
        <header className="panel-h"><RailIcon name="library" size={15} />Library<span className="panel-h-n">{total}</span></header>
        <div className="lib-search">
          <input type="search" value={q} placeholder="Filter titles, or search text…" onChange={(e) => setQ(e.target.value)} aria-label="Search the library" />
        </div>
        {err && <p className="tk-err">{err}</p>}
        {!groups && !err && <p className="mx-meta lib-pad">Loading…</p>}
        {hits && hits.length > 0 && (
          <section className="lib-group">
            <h4 className="lib-sec">Text matches</h4>
            <ul>{hits.map((p) => <li key={p}><button type="button" className={p === path ? "on" : ""} onClick={() => navigate(`/library/${encodeURIComponent(p)}`)}>{p.split("/").pop()?.replace(/\.md$/, "")}</button></li>)}</ul>
          </section>
        )}
        {sections.map((sec) => (
          <section key={sec}>
            <h4 className="lib-sec">{sec}</h4>
            {shown.filter((g) => g.section === sec).map((g) => {
              const isOpen = !!ql || (open[g.path] ?? false);
              return (
                <div className="lib-group" key={g.path}>
                  <button type="button" className="lib-folder" aria-expanded={isOpen} onClick={() => setOpen({ ...open, [g.path]: !isOpen })}>
                    <span className="lib-caret">{isOpen ? "▾" : "▸"}</span>{g.name === sec ? "All" : g.name}<small>{g.notes.length}</small>
                  </button>
                  {isOpen && (
                    <ul>{g.notes.map((n) => (
                      <li key={n.path}>
                        <button type="button" className={n.path === path ? "on" : ""} onClick={() => navigate(`/library/${encodeURIComponent(n.path)}`)}>
                          {n.date && <time>{n.date.slice(5)}</time>}<span>{n.title}</span>
                        </button>
                      </li>
                    ))}</ul>
                  )}
                </div>
              );
            })}
          </section>
        ))}
      </aside>
      <article className="lib-main panel">
        {!path && (
          <div className="lib-empty">
            <RailIcon name="library" size={40} />
            <p>Pick a transcript or source on the left, or search their text.</p>
            <p className="mx-meta">These are the vault's <b>71 - Transcripts</b> and <b>70 - Sources</b> folders. Ask Loki about any of them from chat, too.</p>
          </div>
        )}
        {path && (
          <>
            <header className="lib-head">
              <button type="button" className="lib-back" onClick={() => navigate("/library")} aria-label="Back to the list">‹</button>
              <h2>{title}</h2>
              <div className="lib-acts">
                <button type="button" className="loki-chipbtn" onClick={() => onAsk(`About ${wikilink(path)}: `)} title="Ask Loki about this note">Ask</button>
                <button type="button" className="loki-chipbtn" onClick={() => onAsk(`Summarize ${wikilink(path)} in a few bullet points, then list the three ideas most worth remembering.`)}>Summarize</button>
                <button type="button" className="loki-chipbtn" disabled={busy === "pdf"} onClick={() => void pdf()}>{busy === "pdf" ? "PDF…" : "PDF ↓"}</button>
                <a className="loki-chipbtn" href={obsidianUrl(path)}>Obsidian ↗</a>
              </div>
            </header>
            {doc && doc.meta.length > 0 && (
              <div className="lib-meta">{doc.meta.filter(([k]) => k !== "migrated_from").map(([k, v], i) => <span key={i} className="lib-chip"><i>{k === "tag" ? "#" : `${k}:`}</i>{v}</span>)}</div>
            )}
            <div className="lib-body">{doc ? <Markdown text={doc.body} /> : <p className="mx-meta">Loading…</p>}</div>
          </>
        )}
      </article>
    </div>
  );
}
