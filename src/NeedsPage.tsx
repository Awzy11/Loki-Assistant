import { useState } from "react";
import { plain } from "./plainTitle";
import { artUrl } from "./art";
import { ActionPanel, KIND_LABELS, TaskAnswers, askPrompts } from "./NeedsYou";
import { navigate } from "./router";
import { decideNeedsYou, type NeedsItem, type NeedsYou } from "./transport";

/** `/needs` — what needs you as a card grid, with quick decisions on each card and the full sheet on tap. */
export default function NeedsPage({ data, error, refresh, onAsk }: { data: NeedsYou | null; error: string | null; refresh: () => void; onAsk: (prompt: string) => void }) {
  const [open, setOpen] = useState<NeedsItem | null>(null);
  const [focusId, setFocusId] = useState<string | null>(null);
  const items = data?.items ?? [];
  // One item in focus with its actions; the rest as a short list you can pull forward (UI rules 1, 2, 7).
  const focus = items.find((i) => i.id === focusId) ?? items[0];
  const rest = items.filter((i) => i !== focus);

  return (
    <div className="loki-page ny-page">
      <div className="loki-page-head">
        <h2>Needs you{data ? ` — ${data.weekday} ${data.date}` : ""}</h2>
        <button type="button" className="loki-chipbtn" onClick={() => navigate("/needs/list")}>All as a list</button>
      </div>
      {data?.state.note && <p className="loki-home-note">{data.state.note}</p>}
      {data?.focus.current && <p className="loki-home-note">Now {data.focus.current.start}–{data.focus.current.end}: {data.focus.current.what}</p>}
      {error && <p className="loki-home-err">{error}</p>}
      {focus && (() => {
        const it = focus;
        const decide = (action: "done" | "defer" | "not_now", days?: number) => { setFocusId(null); return decideNeedsYou(it, action, { days }).then(refresh).catch(() => {}); };
        return (
          <article className="now-next ny-focus" key={it.id}>
            <small>{KIND_LABELS[it.kind] ?? it.kind}{it.when ? ` · ${it.when}` : ""}{items.length > 1 ? ` · 1 of ${items.length}` : ""}</small>
            <h2><button type="button" className="ny-title" onClick={() => (it.kind === "loki_task" && it.link ? navigate(it.link) : setOpen(it))}>{plain(it.title)}</button></h2>
            {(it.blurb ?? it.why) && <p className="ny-why">{it.blurb ?? it.why}</p>}
            {it.next_action && <p className="ny-why"><b>Next:</b> {it.next_action}</p>}
            {it.kind === "loki_task" ? <TaskAnswers item={it} onDone={() => { setFocusId(null); refresh(); }} className="now-acts" /> : <div className="now-acts">
              <button type="button" className="now-btn primary" onClick={() => void decide("done")}>Done</button>
              <button type="button" className="now-btn" onClick={() => void decide("defer", 1)}>Tomorrow</button>
              <button type="button" className="now-btn" onClick={() => void decide("not_now")}>Not today</button>
              <button type="button" className="now-btn" onClick={() => onAsk(askPrompts(it)[0].prompt)}>Ask</button>
            </div>}
          </article>
        );
      })()}
      {rest.length > 0 && (
        <section className="now-card ny-rest">
          <h3>Also waiting · {rest.length}</h3>
          <ul>
            {rest.map((it) => (
              <li key={it.id}>
                <button type="button" className="ny-pick" onClick={() => setFocusId(it.id)}>
                  <span>{plain(it.title)}</span>
                  <em>{KIND_LABELS[it.kind] ?? it.kind}{it.when ? ` · ${it.when}` : ""}</em>
                </button>
              </li>
            ))}
          </ul>
        </section>
      )}
      {items.length === 0 && <p className="loki-home-foot">{data ? "Nothing needs you right now" : "Loading…"}</p>}
      {data && (data.hidden_by_capacity > 0 || data.snoozed > 0) && (
        <p className="loki-home-foot">
          {data.hidden_by_capacity > 0 && `${data.hidden_by_capacity} more held back to keep today light. `}
          {data.snoozed > 0 && `${data.snoozed} set aside or deferred.`}
        </p>
      )}
      {open && (
        <div className="loki-home-sheet-wrap" onClick={() => setOpen(null)}>
          <div className="loki-home-sheet" onClick={(e) => e.stopPropagation()} role="dialog" aria-label={open.title}>
            <div className="loki-home-sheet-art" style={{ backgroundImage: artUrl(open.id, open.kind, `${open.title} ${open.why}`) }}>
              <div className="loki-home-shade" />
              <span className="loki-home-pill">{KIND_LABELS[open.kind] ?? open.kind}{open.when ? ` · ${open.when}` : ""}</span>
              <h2>{open.title}</h2>
              <button type="button" className="loki-home-close" onClick={() => setOpen(null)} aria-label="Close">✕</button>
            </div>
            <ActionPanel
              item={open}
              onDone={() => {
                setOpen(null);
                refresh();
              }}
              onAsk={(p) => {
                setOpen(null);
                onAsk(p);
              }}
            />
          </div>
        </div>
      )}
    </div>
  );
}
