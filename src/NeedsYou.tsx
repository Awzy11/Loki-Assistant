import { useEffect, useState } from "react";
import { decideNeedsYou, getNeedsYou, type NeedsItem, type NeedsYou } from "./transport";

const KIND_LABEL: Record<string, string> = { task: "Today", event: "Calendar", sprint: "This sprint", loki: "Loki" };

/** Prompts for "Ask Loki": they pre-fill a new conversation (nothing is sent until you press Send). */
export function askPrompts(item: NeedsItem): { label: string; prompt: string }[] {
  const ctx = `${item.title}${item.when ? ` (${item.when})` : ""}. ${item.why}.${item.next_action ? ` Next action noted: ${item.next_action}.` : ""}`;
  return [
    { label: "Work on this", prompt: `Help me make progress on: ${ctx} Read the relevant notes first, then suggest the smallest next step and do it if it's safe.` },
    { label: "Draft an email", prompt: `Draft a short email for: ${ctx} Ask me who it's to and the key points if you need them. Don't send anything; show the draft here.` },
    { label: "Research", prompt: `Research this for me: ${ctx} Use your vault search and web tools, then give a short brief with sources and what I should do next.` },
  ];
}

/** Everything you can do with one item: decide, rate, and hand it to Loki. */
export function ActionPanel({ item, onDone, onAsk }: { item: NeedsItem; onDone: () => void; onAsk?: (prompt: string) => void }) {
  const [reason, setReason] = useState("");
  const [busy, setBusy] = useState(false);
  const [rated, setRated] = useState<"up" | "down" | null>(null);
  const [err, setErr] = useState<string | null>(null);

  async function act(action: "done" | "defer" | "not_now", days?: number) {
    setBusy(true);
    setErr(null);
    try {
      await decideNeedsYou(item, action, { days, reason });
      onDone();
    } catch (e) {
      setErr(String(e instanceof Error ? e.message : e));
      setBusy(false);
    }
  }
  async function rate(r: "up" | "down") {
    setRated(r);
    try {
      await decideNeedsYou(item, "rate", { rating: r, reason });
    } catch (e) {
      setErr(String(e instanceof Error ? e.message : e));
    }
  }

  return (
    <div className="loki-ny-panel">
      <p className="loki-ny-why">{item.blurb ?? item.why}</p>
      {item.blurb && <p className="loki-ny-source">{item.why}</p>}
      {item.next_action && <p className="loki-ny-next"><b>Next:</b> {item.next_action}</p>}
      <input className="loki-ny-reason" value={reason} onChange={(e) => setReason(e.target.value)} placeholder="Reason for future-you (optional)" disabled={busy} />
      <div className="loki-ny-actions">
        <button type="button" disabled={busy} onClick={() => act("done")}>Done</button>
        <button type="button" disabled={busy} onClick={() => act("defer", 1)}>Tomorrow</button>
        <button type="button" disabled={busy} onClick={() => act("defer", 3)}>In 3 days</button>
        <button type="button" disabled={busy} onClick={() => act("defer", 7)}>Next week</button>
        <button type="button" disabled={busy} onClick={() => act("not_now")}>Not today</button>
        <span className="loki-ny-rate">
          <button type="button" className={rated === "up" ? "loki-ny-on" : ""} onClick={() => rate("up")} title="Useful to see">👍</button>
          <button type="button" className={rated === "down" ? "loki-ny-on" : ""} onClick={() => rate("down")} title="Shouldn't be here">👎</button>
        </span>
      </div>
      {onAsk && (
        <div className="loki-ny-actions loki-ny-ask">
          <span>Ask Loki</span>
          {askPrompts(item).map((a) => (
            <button type="button" key={a.label} onClick={() => onAsk(a.prompt)}>{a.label}</button>
          ))}
        </div>
      )}
      {err && <p className="loki-ny-err">{err}</p>}
    </div>
  );
}

function Card({ item, onDone, onAsk }: { item: NeedsItem; onDone: () => void; onAsk?: (prompt: string) => void }) {
  return (
    <article className="loki-ny-card">
      <div className="loki-ny-meta">
        <span className={`loki-ny-kind loki-ny-kind-${item.kind}`}>{KIND_LABEL[item.kind] ?? item.kind}</span>
        {item.when && <span className="loki-ny-when">{item.when}</span>}
      </div>
      <h3>{item.title}</h3>
      <ActionPanel item={item} onDone={onDone} onAsk={onAsk} />
    </article>
  );
}

/** What needs the owner now — a short, ranked list from the vault and Loki's own queue. */
export const KIND_LABELS = KIND_LABEL;

export default function NeedsYouPage({ onCount, onAsk }: { onCount?: (n: number) => void; onAsk?: (prompt: string) => void }) {
  const [data, setData] = useState<NeedsYou | null>(null);
  const [error, setError] = useState<string | null>(null);

  function refresh() {
    getNeedsYou()
      .then((d) => {
        setData(d);
        onCount?.(d.items.length);
      })
      .catch((e) => setError(String(e instanceof Error ? e.message : e)));
  }
  useEffect(() => {
    refresh();
    const t = window.setInterval(refresh, 5 * 60 * 1000);
    return () => window.clearInterval(t);
  }, []);

  return (
    <div className="loki-ny">
      <div className="loki-ny-head">
        <h2>Needs you{data ? ` — ${data.weekday} ${data.date}` : ""}</h2>
        <button type="button" onClick={refresh}>Refresh</button>
      </div>
      {error && <div className="loki-settings-status">{error}</div>}
      {data?.state.note && <p className="loki-ny-note">{data.state.note}</p>}
      {data?.focus.current && (
        <p className="loki-ny-focus">Now ({data.focus.current.start}–{data.focus.current.end}): {data.focus.current.what}</p>
      )}
      {data?.focus.next && !data.focus.current && (
        <p className="loki-ny-focus">Next block ({data.focus.next.start}–{data.focus.next.end}): {data.focus.next.what}</p>
      )}
      {data && data.items.length === 0 && <div className="loki-settings-status">Nothing needs you right now.</div>}
      {data?.items.map((it) => <Card key={it.id} item={it} onDone={refresh} onAsk={onAsk} />)}
      {data && (data.hidden_by_capacity > 0 || data.snoozed > 0) && (
        <p className="loki-ny-foot">
          {data.hidden_by_capacity > 0 && `${data.hidden_by_capacity} more held back to keep today light. `}
          {data.snoozed > 0 && `${data.snoozed} set aside or deferred.`}
        </p>
      )}
    </div>
  );
}
