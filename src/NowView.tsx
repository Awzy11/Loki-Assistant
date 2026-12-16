import { useState } from "react";
import { navigate } from "./router";
import { addCapture, type NeedsYou } from "./transport";
import { ItemCheck } from "./TaskCheck";

/** Now: the default Home (Segmented Layout plan, 15 Dec). About four things on screen: the one next thing, Today's 3,
 *  the rest of the day, and a row of one-line chips that open their pages. "Show everything" brings back the full
 *  dashboard. Nothing here marks anything as missed: "Not now" just shows the following item. */

const find = (data: NeedsYou | null, kind: string) => data?.briefings?.find((b) => b.kind === kind);
const hhmm = (m: number | null | undefined) => (m === null || m === undefined ? "" : `${String(Math.floor(m / 60)).padStart(2, "0")}:${String(m % 60).padStart(2, "0")}`);

type Win = { start: number | null; end: number | null; when: string; type: string; what: string; current: boolean };
type Mit = { n: number; text: string; state: "done" | "open" | "unknown" };

export const SHOW_ALL_KEY = "loki-show-everything";

export default function NowView({ data, now, onShowAll }: { data: NeedsYou | null; now: Date; onShowAll: () => void }) {
  const shape = find(data, "shape"), mail = find(data, "mail"), week = find(data, "week"), news = find(data, "news");
  const sd = (shape?.data ?? {}) as { windows?: Win[]; mits?: Mit[]; mits_title?: string };
  const nowMin = now.getHours() * 60 + now.getMinutes();
  const wins = (sd.windows ?? []).filter((w) => w.start !== null && w.what);
  const upcoming = wins.filter((w) => w.current || (w.start ?? 0) >= nowMin);
  const [skip, setSkip] = useState(0);
  const [moved, setMoved] = useState<string[]>([]);
  const queue = upcoming.filter((w) => !moved.includes(w.what));
  const next = queue[Math.min(skip, Math.max(queue.length - 1, 0))];
  const later = queue.filter((w) => w !== next).slice(0, 4);
  const mits = sd.mits ?? [];

  const mailAction = (mail?.rows ?? []).filter((r) => r.status === "warn").length;
  const active = ((week?.data as { active?: { done: boolean }[] } | undefined)?.active ?? []);
  const chips: { label: string; href: string }[] = [];
  if (mail) chips.push({ label: mailAction ? `${mailAction} emails need action` : "Mail", href: "/mail" });
  if (active.length) chips.push({ label: `Week ${active.filter((a) => a.done).length}/${active.length}`, href: "/b/week" });
  if (news) chips.push({ label: "News", href: "/news" });

  const moveToTomorrow = async (w: Win) => {
    setMoved((m) => [...m, w.what]);
    try {
      await addCapture(`Move to tomorrow: ${w.what}${w.when ? ` (was ${w.when})` : ""}`);
    } catch {
      setMoved((m) => m.filter((x) => x !== w.what));
    }
  };

  return (
    <div className="now">

      <section className="now-next">
        {next ? (
          <>
            <small>{next.current ? "Now" : "Next up"} · {hhmm(next.start)}–{hhmm(next.end)}{next.type ? ` · ${next.type}` : ""}</small>
            <h2>{next.what}</h2>
            <div className="now-acts">
              <button type="button" className="now-btn primary" onClick={() => navigate(data?.date ? `/day/${data.date}` : "/day")}>Open the day</button>
              {queue.length > 1 && <button type="button" className="now-btn" onClick={() => setSkip((s) => (s + 1) % queue.length)}>Not now</button>}
              <button type="button" className="now-btn" onClick={() => void moveToTomorrow(next)}>Move to tomorrow</button>
            </div>
          </>
        ) : (
          <>
            <small>Next up</small>
            <h2>{wins.length ? "Nothing else is scheduled today." : "No Focus Windows in today's note yet."}</h2>
            <div className="now-acts"><button type="button" className="now-btn primary" onClick={() => navigate("/routine/bod")}>{wins.length ? "Open the day" : "Plan the day"}</button></div>
          </>
        )}
        {moved.length > 0 && <p className="now-note">Added to captures for tomorrow's BOD: {moved.join(", ")}</p>}
      </section>

      <div className="now-row">
        <section className="now-card">
          <h3>{sd.mits_title || "Today's 3"}</h3>
          {mits.length ? (
            <ul className="now-mits">
              {mits.map((m) => <li key={m.n} className={m.state === "done" ? "done" : ""}>{shape?.source_path ? <ItemCheck path={shape.source_path} list="mit" n={m.n} done={m.state === "done"} /> : <span className="now-box" aria-hidden="true" />}{m.text}</li>)}
            </ul>
          ) : <p className="now-dim">Not set yet.</p>}
        </section>
        <section className="now-card">
          <h3>Rest of the day</h3>
          {later.length ? (
            <ol className="now-later">
              {later.map((w, i) => <li key={i}><time>{hhmm(w.start)}</time><span>{w.what}</span></li>)}
            </ol>
          ) : <p className="now-dim">Clear after this.</p>}
        </section>
      </div>

      <div className="now-chips">
        {chips.map((c) => <button type="button" key={c.href} className="now-chip" onClick={() => navigate(c.href)}>{c.label}</button>)}
        <button type="button" className="now-chip ghost" onClick={onShowAll}>Show everything</button>
      </div>
    </div>
  );
}
