import { useEffect, useState } from "react";
import { notePdf, notesFind } from "./transport";

/** Find a vault note and download it as a PDF handout (rendered on the server). */
export default function PdfExport() {
  const [q, setQ] = useState("");
  const [found, setFound] = useState<string[]>([]);
  const [busy, setBusy] = useState("");
  const [err, setErr] = useState("");
  useEffect(() => {
    if (q.trim().length < 2) { setFound([]); return; }
    const t = setTimeout(() => { notesFind(q).then(setFound).catch(() => setFound([])); }, 300);
    return () => clearTimeout(t);
  }, [q]);
  async function go(p: string) {
    setBusy(p); setErr("");
    try { await notePdf(p); } catch (e) { setErr(String(e instanceof Error ? e.message : e)); }
    setBusy("");
  }
  return (
    <section className="mx-card nt-pdf">
      <h3>Export a note as PDF</h3>
      <input type="search" value={q} placeholder="Find a note…" onChange={(e) => setQ(e.target.value)} />
      {found.length > 0 && (
        <ul>{found.map((p) => (
          <li key={p}>
            <span>{p}</span>
            <button type="button" className="loki-chipbtn" disabled={busy !== ""} onClick={() => void go(p)}>{busy === p ? "Making PDF…" : "PDF ↓"}</button>
          </li>
        ))}</ul>
      )}
      {err && <p className="tk-err">{err}</p>}
    </section>
  );
}
