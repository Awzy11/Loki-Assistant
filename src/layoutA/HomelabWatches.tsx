import { useCallback, useEffect, useState } from "react";
import { navigate } from "../router";
import { getBreaches, getPatches, previewPatch, rebootHost, runPatch, type Breach, type PatchItem, type PatchPlan, type PatchPreview } from "../transport";

/** Patch Watch for the Home lab panel: shown only when there are open updates. Each runnable update goes preview → confirm →
 *  run (backup first) → result here; a reboot is a separate button with its own confirm. lab-server, gpu-box and network gear get the
 *  steps or a command to paste instead. */
export function PatchWatchSection() {
  const [items, setItems] = useState<PatchItem[] | null>(null);
  const [preview, setPreview] = useState<PatchPreview | null>(null);
  const [busy, setBusy] = useState<string | null>(null);
  const [err, setErr] = useState<string | null>(null);
  const [reboot, setReboot] = useState<string | null>(null);
  const [copied, setCopied] = useState<string | null>(null);
  const load = useCallback(() => { getPatches().then((r) => setItems(r.items)).catch(() => setItems([])); }, []);
  useEffect(() => { load(); const t = setInterval(load, 15000); return () => clearInterval(t); }, [load]);
  if (!items || items.length === 0) return null;

  const ask = async (p: PatchPlan) => {
    setErr(null); setBusy(p.id); setPreview(null);
    try { setPreview(await previewPatch(p.id)); } catch (e) { setErr(String((e as Error).message || e)); } finally { setBusy(null); }
  };
  const go = async () => {
    if (!preview) return;
    setErr(null); setBusy(preview.plan);
    try { await runPatch(preview.token); setPreview(null); load(); } catch (e) { setErr(String((e as Error).message || e)); } finally { setBusy(null); }
  };
  const doReboot = async (host: string) => {
    setErr(null);
    try { const r = await rebootHost(host, `reboot ${host}`); setErr(`${r.host}: ${r.note}`); setReboot(null); } catch (e) { setErr(String((e as Error).message || e)); }
  };

  return (
    <section className="spp-sec pw">
      <h2 className="spp-h">Patch Watch</h2>
      {items.map((it) => (
        <div key={it.path} className={`pw-item ${it.urgency === "actively-exploited" ? "urgent" : ""}`}>
          <div className="pw-title">
            <span className={`sm-dot ${it.urgency === "actively-exploited" ? "bad" : "warn"}`} />
            <span className="pw-name" title={it.path}>{it.title}</span>
          </div>
          {it.urgency === "actively-exploited" && <div className="pw-sub">Actively exploited{it.cve ? ` · ${it.cve}` : ""}</div>}
          {it.plans.map((p) => {
            const run = it.runs[p.id];
            return (
              <div key={p.id} className="pw-plan">
                {p.kind === "manual" ? (
                  <details className="pw-manual">
                    <summary>{p.label}</summary>
                    <pre className="pw-pre">{p.manual}</pre>
                    {p.manual && /\n|ssh /.test(p.manual) && (
                      <button type="button" className="loki-chipbtn" onClick={() => { navigator.clipboard?.writeText(p.manual ?? ""); setCopied(p.id); }}>{copied === p.id ? "Copied" : "Copy command"}</button>
                    )}
                  </details>
                ) : (
                  <button type="button" className="loki-chipbtn pw-btn" disabled={busy !== null || run?.status === "running"} onClick={() => ask(p)}>
                    {run?.status === "running" ? `${p.label}: running…` : busy === p.id ? "Checking…" : p.label}
                  </button>
                )}
                {preview?.plan === p.id && (
                  <div className="pw-confirm" role="dialog" aria-label="Confirm update">
                    <div className="pw-k">Host: <b>{preview.host}</b></div>
                    <div className="pw-k">What will change{preview.changes.length > 1 ? ` (${preview.changes.length})` : ""}:</div>
                    {preview.changes.length ? <pre className="pw-pre">{preview.changes.join("\n")}</pre> : <div className="tp-empty">Nothing to update right now.</div>}
                    <div className="pw-k">{preview.backup}</div>
                    <div className="pw-k">{preview.reboot}</div>
                    <div className="pw-row">
                      <button type="button" className="loki-chipbtn pw-go" disabled={busy !== null || preview.changes.length === 0} onClick={go}>Run the update</button>
                      <button type="button" className="loki-chipbtn" onClick={() => setPreview(null)}>Cancel</button>
                    </div>
                  </div>
                )}
                {run && run.status !== "running" && (
                  <details className="pw-result" open={run.status === "failed"}>
                    <summary className={run.status === "failed" ? "bad" : "ok"}>{run.status === "done" ? "Updated" : "Didn't finish"} · {new Date(run.at * 1000).toLocaleString()}</summary>
                    <pre className="pw-pre">{run.output}</pre>
                  </details>
                )}
                {run?.reboot_required && (reboot === p.host ? (
                  <div className="pw-confirm" role="dialog" aria-label="Confirm reboot">
                    <div className="pw-k">Reboot <b>{p.host}</b> in one minute? Its services stop until it's back.</div>
                    <div className="pw-row">
                      <button type="button" className="loki-chipbtn pw-go" onClick={() => doReboot(p.host)}>Yes, reboot {p.host}</button>
                      <button type="button" className="loki-chipbtn" onClick={() => setReboot(null)}>Cancel</button>
                    </div>
                  </div>
                ) : <button type="button" className="loki-chipbtn" onClick={() => setReboot(p.host)}>Reboot {p.host}…</button>)}
              </div>
            );
          })}
        </div>
      ))}
      {err && <div className="pw-err">{err}</div>}
    </section>
  );
}

/** Breach Watch for the Home lab panel: the latest incidents, unread first. */
export function BreachSection() {
  const [list, setList] = useState<Breach[] | null>(null);
  const [unread, setUnread] = useState(0);
  useEffect(() => { getBreaches().then((r) => { setList(r.incidents); setUnread(r.unread); }).catch(() => setList([])); }, []);
  return (
    <section className="spp-sec">
      <h2 className="spp-h">Breach Watch{unread ? ` · ${unread} new` : ""}</h2>
      {list === null ? <div className="tp-empty">Loading…</div> : list.length === 0 ? <div className="tp-empty">No incidents.</div> : list.slice(0, 5).map((b) => (
        <button type="button" key={b.id} className="spp-row pw-breach" onClick={() => navigate(`/breach/${encodeURIComponent(b.id)}`)}>
          <span className={`sm-dot ${b.seen ? "dim" : "warn"}`} />
          <span className="spp-k">{b.entity || b.headline}</span>
          <span className="spp-v" title={b.headline}>{b.date}</span>
        </button>
      ))}
      <button type="button" className="tp-more" onClick={() => navigate("/breach")}>All incidents</button>
    </section>
  );
}
