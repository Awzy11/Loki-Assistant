import { useEffect, useState } from "react";
import { meetingApi } from "../features/meeting_vault/meetingRecorder";
import { RailIcon } from "../Rail";
import { navigate } from "../router";
import { fitnessOverview, getCaptures, type FitnessOverview, type NeedsYou } from "../transport";
import { briefingOf, lastBackup, spaceStatus, type SpaceA } from "./spaces";
import { BreachSection, PatchWatchSection } from "./HomelabWatches";

/** The top of a space: what it is, its status, and its own chat box. Sending opens the space's conversation. */
export type SpaceTab = "overview" | "chat";
export const spaceTabKey = (k: string) => `loki.space.${k}.tab`;

export function SpaceHeader({ sp, data, tab, onTab, onAskInSpace }: { sp: SpaceA; data: NeedsYou | null; tab: SpaceTab; onTab: (t: SpaceTab) => void; onAskInSpace: (sp: SpaceA, text: string) => void }) {
  const [text, setText] = useState("");
  const st = spaceStatus(data, sp);
  const submit = () => { const t = text.trim(); if (!t) return; setText(""); onAskInSpace(sp, t); };
  return (
    <header className="sh">
      <div className="sh-top">
        <RailIcon name={sp.icon} size={20} />
        <h1 className="sh-title">{sp.label}</h1>
        {st && <span className={`sm-status ${st.tone}`}>{st.text}</span>}
        {sp.local && <span className="sh-local" title="This space's chat stays on the local model">Local only</span>}
      </div>
      <div className="sh-tabs" role="tablist">
        <button type="button" role="tab" aria-selected={tab === "overview"} className={`tp-tab${tab === "overview" ? " on" : ""}`} onClick={() => onTab("overview")}>Overview</button>
        <button type="button" role="tab" aria-selected={tab === "chat"} className={`tp-tab${tab === "chat" ? " on" : ""}`} onClick={() => onTab("chat")}>{sp.label} chat</button>
      </div>
      {tab === "overview" && <form className="sh-ask" onSubmit={(e) => { e.preventDefault(); submit(); }}>
        <input value={text} onChange={(e) => setText(e.target.value)} placeholder={`Ask about ${sp.label.toLowerCase()}…`} aria-label={`Ask Loki about ${sp.label}`} />
        <button type="submit" className="loki-chipbtn" disabled={!text.trim()}>Ask</button>
      </form>}
    </header>
  );
}

/** Loads something for a panel once per space visit; keeps the last value and never throws. */
function useLoad<T>(key: string, load: (() => Promise<T>) | null): T | null {
  const [v, setV] = useState<T | null>(null);
  useEffect(() => {
    if (!load) return;
    let live = true;
    load().then((x) => live && setV(x)).catch(() => {});
    return () => { live = false; };
  }, [key]); // eslint-disable-line react-hooks/exhaustive-deps
  return v;
}

type MeetingSession = { id: number; title: string; started: number; ended: number | null; pending?: number };
const when = (unix: number) => new Date(unix * 1000).toLocaleDateString([], { weekday: "short", month: "short", day: "numeric" });

/** Fitness: the day's plan first, then the rest of this week's sessions. */
function FitnessSection() {
  const ov = useLoad<FitnessOverview>("fitness", fitnessOverview);
  if (!ov) return null;
  const today = ov.notes.filter((n) => n.date === ov.today);
  const rest = ov.notes.filter((n) => n.date !== ov.today);
  const row = (n: FitnessOverview["notes"][number]) => (
    <button type="button" key={n.path} className="spp-row spp-btn" onClick={() => navigate(`/fitness/s:${n.path}`)}>
      <span className={`sm-dot ${n.logged ? "ok" : "dim"}`} />
      <span className="spp-k">{n.title.replace(/^\d{4}-\d{2}-\d{2} — /, "")}</span>
      <span className="spp-v">{n.logged ? "logged" : n.date === ov.today ? "today" : n.date.slice(5)}</span>
    </button>
  );
  return (
    <>
      <section className="spp-sec">
        <h2 className="spp-h">Today's plan</h2>
        {today.length ? today.map(row) : <div className="tp-empty">No session planned today. Rest counts too.</div>}
      </section>
      {rest.length > 0 && <section className="spp-sec"><h2 className="spp-h">This week</h2>{rest.map(row)}</section>}
    </>
  );
}

/** Library: the latest captures, newest first. */
function LibrarySection() {
  const c = useLoad("captures", getCaptures);
  const items = (c?.items ?? []).slice(-8).reverse();
  return (
    <section className="spp-sec">
      <h2 className="spp-h">Recent captures</h2>
      {items.length ? items.map((t, i) => <div key={i} className="spp-row spp-text">{t.replace(/^- (\[ \] )?/, "")}</div>) : <div className="tp-empty">No captures yet.</div>}
    </section>
  );
}

/** Meetings: anything still recording or being processed, then the most recent ones. */
function MeetingsSection() {
  const list = useLoad<MeetingSession[]>("meetings", async () => (await meetingApi("sessions")).json());
  if (!list) return <section className="spp-sec"><h2 className="spp-h">Meetings</h2><div className="tp-empty">The meeting worker isn't answering.</div></section>;
  const going = list.filter((m) => m.ended === null || (m.pending ?? 0) > 0);
  const recent = list.filter((m) => !going.includes(m)).sort((a, b) => b.started - a.started).slice(0, 6);
  const row = (m: MeetingSession, state: string) => (
    <button type="button" key={m.id} className="spp-row spp-btn" onClick={() => navigate(`/meeting/${m.id}`)}>
      <span className={`sm-dot ${state === "recording" ? "ok" : "dim"}`} />
      <span className="spp-k">{m.title || "Untitled"}</span>
      <span className="spp-v">{state || when(m.started)}</span>
    </button>
  );
  return (
    <>
      <section className="spp-sec"><h2 className="spp-h">In progress</h2>{going.length ? going.map((m) => row(m, m.ended === null ? "recording" : "notes coming")) : <div className="tp-empty">Nothing recording.</div>}</section>
      <section className="spp-sec"><h2 className="spp-h">Recent</h2>{recent.length ? recent.map((m) => row(m, "")) : <div className="tp-empty">No meetings yet.</div>}</section>
    </>
  );
}

/** The space's own side panel (in place of Tasks). Home lab gets systems, backups and shortcuts; other spaces show their
 *  briefing's rows when there are any, plus shortcuts. */
export function SpacePanel({ sp, data, onTroubleshoot, onAsk }: { sp: SpaceA; data: NeedsYou | null; onTroubleshoot: () => void; onAsk: (text: string) => void }) {
  const b = briefingOf(data, sp.kind);
  const rows = (b?.rows ?? []).filter((r) => !r.heading);
  const shortcuts: { label: string; go: () => void }[] =
    sp.key === "homelab"
      ? [
          { label: "Troubleshoot", go: onTroubleshoot },
          { label: "Workflows", go: () => navigate("/b/workflows") },
          { label: "Network page", go: () => navigate("/b/network") },
        ]
      : sp.key === "fitness"
        ? [{ label: "Training flags", go: () => navigate("/fitness/flags") }, { label: "Records", go: () => navigate("/fitness/prs") }]
        : sp.key === "money"
          ? [{ label: "Money page", go: () => navigate("/b/finance") }]
          : [];
  const backup = sp.key === "homelab" ? lastBackup(data) : null;
  const systems = sp.key === "homelab" ? rows.filter((r) => !/^backup/i.test(r.head)) : rows;
  return (
    <aside className="tp spp" aria-label={`${sp.label} panel`}>
      <div className="tp-h">{sp.label}</div>
      <div className="tp-body">
        {b?.blurb && <p className="spp-blurb">{b.blurb}</p>}
        {sp.key === "fitness" && <FitnessSection />}
        {sp.key === "library" && <LibrarySection />}
        {sp.key === "meetings" && <MeetingsSection />}
        {sp.local && <p className="spp-note">Shown from this computer's own data. Nothing here is sent to a cloud model, and this space's chat stays local.</p>}
        {sp.key === "homelab" && <PatchWatchSection />}
        {sp.key === "homelab" && <BreachSection />}
        {sp.key === "homelab" && (() => {
          // The centre already shows every system; this panel shows only what needs a look, then the actions.
          const look = rows.filter((r) => r.status === "warn" || r.status === "fail");
          return (
            <section className="spp-sec">
              <h2 className="spp-h">Needs a look</h2>
              {look.length ? look.map((r, i) => (
                <div key={i} className="spp-row">
                  <span className={`sm-dot ${r.status === "fail" ? "bad" : "warn"}`} />
                  <span className="spp-k">{r.head}</span>
                  <span className="spp-v" title={r.text}>{r.text}</span>
                </div>
              )) : <div className="tp-empty">Nothing needs a look{backup ? ` · last backup ${backup.ok ? "ok" : "needs a check"}` : ""}.</div>}
            </section>
          );
        })()}
        {sp.key !== "homelab" && systems.length > 0 && (
          <section className="spp-sec">
            <h2 className="spp-h">{sp.key === "mail" || sp.key === "news" ? "Items" : "Now"}</h2>
            {systems.slice(0, 12).map((r, i) => (
              <div key={i} className="spp-row">
                <span className={`sm-dot ${r.status === "fail" ? "bad" : r.status === "warn" ? "warn" : r.status === "ok" ? "ok" : "dim"}`} />
                <span className="spp-k">{r.head}</span>
                <span className="spp-v" title={r.text}>{r.text}</span>
              </div>
            ))}
          </section>
        )}
        {!b && rows.length === 0 && !["fitness", "library", "meetings"].includes(sp.key) && <div className="tp-empty">No status for this space yet.</div>}
        {shortcuts.length > 0 && (
          <section className="spp-sec">
            <h2 className="spp-h">{sp.key === "homelab" ? "Actions" : "Shortcuts"}</h2>
            <div className="spp-shorts">{shortcuts.map((s) => <button type="button" key={s.label} className="loki-chipbtn" onClick={s.go}>{s.label}</button>)}</div>
          </section>
        )}
        {sp.key === "homelab" && <button type="button" className="tp-more" onClick={() => onAsk("Give me a status check of the home lab: anything down, backups, and anything I should look at.")}>Ask Loki for a status check</button>}
      </div>
    </aside>
  );
}
