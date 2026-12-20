import { useEffect, useMemo, useState } from "react";
import { fitnessNote } from "../../transport";
import { plainMd } from "./fitnessNote";
import { navigate } from "../../router";

/** Personal Records, one card per lift: best calculated 1RM and best actual 1RM by default, the top three
 *  sessions by calculated 1RM on request. Calculated 1RM uses Epley: weight × (1 + reps / 30). Timed events
 *  rank by fastest time instead. The note itself stays the source; "Edit the table" opens it. */
const PRS = "80 - Reference/Health/Personal Records.md";

type Row = { lift: string; best: string; date: string; session: string; notes: string; w?: number; reps?: number; actual?: boolean; e1rm?: number; secs?: number; count?: number };

/** Session link as words, without the date that's already shown beside it. */
const sess = (s: string) => plainMd(s).replace(/\s*—?\s*\d{4}-\d{2}-\d{2}\s*—?\s*/g, " ").trim();

const cells = (l: string) => l.trim().replace(/^\|/, "").replace(/\|$/, "").split("|").map((c) => c.trim());

export function parseBest(best: string): Partial<Row> {
  const b = best.replace(/,/g, "");
  if (/1\s*RM|\b1RM\b/i.test(b)) { const w = parseFloat(b); if (w) return { w, reps: 1, actual: true, e1rm: w }; }
  const m = b.match(/(\d+(?:\.\d+)?)\s*(?:lb|lbs)?\s*[×x*]\s*(\d+)/i);
  if (m) { const w = +m[1], reps = +m[2]; return { w, reps, actual: reps === 1, e1rm: reps === 1 ? w : Math.round(w * (1 + reps / 30)) }; }
  const t = b.match(/^(\d+):(\d{2})(?:\.(\d+))?/);
  if (t) return { secs: +t[1] * 60 + +t[2] + (t[3] ? +`0.${t[3]}` : 0) };
  const n = b.match(/^(\d+(?:\.\d+)?)/);
  if (n) return { count: +n[1] };
  return {};
}

export default function PrBoard() {
  const [md, setMd] = useState<string | null>(null);
  const [err, setErr] = useState("");
  const [open, setOpen] = useState<Set<string>>(new Set());
  useEffect(() => { fitnessNote(PRS).then((n) => setMd(n.content)).catch((e) => setErr(String(e))); }, []);
  const lifts = useMemo(() => {
    const out = new Map<string, Row[]>();
    if (!md) return out;
    const ls = md.split("\n");
    const h = ls.findIndex((l) => /^\|\s*Lift/i.test(l.trim()));
    for (let i = h + 2; h >= 0 && ls[i]?.trim().startsWith("|"); i++) {
      const [lift, best = "", date = "", session = "", notes = ""] = cells(ls[i]);
      if (!lift) continue;
      const r: Row = { lift, best, date, session, notes, ...parseBest(best) };
      out.set(lift, [...(out.get(lift) ?? []), r]);
    }
    return out;
  }, [md]);

  const toggle = (k: string) => setOpen((s) => { const n = new Set(s); if (n.has(k)) n.delete(k); else n.add(k); return n; });
  const line = (r: Row, what: string) => (
    <div className="pr-line">
      <span className="pr-what">{what}</span>
      <b>{r.e1rm && !r.actual ? `${r.e1rm} lb` : r.best}</b>
      <span className="pr-sub">{r.e1rm && !r.actual ? `from ${r.best} · ` : ""}{r.date}{r.session && sess(r.session) ? ` · ${sess(r.session)}` : ""}</span>
    </div>
  );

  return (
    <div className="loki-page fit pr-board">
      <div className="fit-bar">
        <button type="button" className="loki-chipbtn" onClick={() => navigate("/fitness")}>‹ Week</button>
        <b className="fit-name">Personal Records</b>
        <button type="button" className="loki-chipbtn" onClick={() => navigate("/fitness/prs-edit")}>Edit the table</button>
      </div>
      <p className="loki-home-note">Best calculated and actual 1RM for each lift. Calculated 1RM = weight × (1 + reps ÷ 30). Tap a lift for its top three sessions.</p>
      {err && <p className="loki-home-note">{err}</p>}
      {md === null && !err && <p className="loki-home-note">Opening…</p>}
      <div className="pr-grid">
        {[...lifts.entries()].map(([lift, rows]) => {
          const lifted = rows.filter((r) => r.e1rm);
          const timed = rows.filter((r) => r.secs !== undefined);
          const calc = lifted.filter((r) => !r.actual).sort((a, b) => b.e1rm! - a.e1rm!)[0];
          const act = lifted.filter((r) => r.actual).sort((a, b) => b.e1rm! - a.e1rm!)[0];
          const hist = lifted.length ? [...lifted].sort((a, b) => b.e1rm! - a.e1rm!).slice(0, 3)
            : timed.length ? [...timed].sort((a, b) => a.secs! - b.secs!).slice(0, 3)
            : [...rows].sort((a, b) => (b.count ?? 0) - (a.count ?? 0)).slice(0, 3);
          const isOpen = open.has(lift);
          return (
            <section key={lift} className="pr-card">
              <button type="button" className="pr-head" aria-expanded={isOpen} onClick={() => toggle(lift)}>
                <h3>{lift}</h3><span className="pr-more">{rows.length > 1 ? (isOpen ? "Hide history ▴" : "History ▾") : ""}</span>
              </button>
              {calc && line(calc, "Calculated 1RM")}
              {act && line(act, "Actual 1RM")}
              {!calc && !act && line(hist[0], timed.length ? "Fastest" : "Best")}
              {isOpen && (
                <ol className="pr-hist">
                  {hist.map((r, i) => (
                    <li key={i}>
                      <b>{r.e1rm ? `${r.e1rm} lb` : r.best}</b>
                      <span>{r.e1rm ? `${r.best} · ` : ""}{r.date}{r.session && sess(r.session) ? ` · ${sess(r.session)}` : ""}</span>
                      {r.notes && <small>{plainMd(r.notes)}</small>}
                    </li>
                  ))}
                </ol>
              )}
            </section>
          );
        })}
      </div>
    </div>
  );
}
