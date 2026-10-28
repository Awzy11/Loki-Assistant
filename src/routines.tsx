import { createContext, useContext, useState } from "react";

/** Starts a slash command (`/news`, …) in a fresh chat and sends it. Provided by App. */
export const RunContext = createContext<(command: string) => void>(() => {});

type Routine = { cmd: string; label: string; hint: string; url?: string };

const BOD: Routine = { cmd: "/bod", label: "Start the day", hint: "Morning standup: reads your notes, asks for metrics, locks today's schedule." };
const EOD: Routine = { cmd: "/eod", label: "Close the day", hint: "End-of-day closeout: fills the daily note, moves leftovers to the backlog." };
const BOW: Routine = { cmd: "/bow", label: "Plan the week", hint: "Monday sprint launch: capacity, backlog pull, week map." };
const EOW: Routine = { cmd: "/eow", label: "Close the week", hint: "Sprint review and retrospective, then archives the week." };
const NEWS: Routine = { cmd: "/news", label: "Fetch today's news", hint: "Summarizes today's unread Miniflux articles into the vault." };
const MARKET: Routine = { cmd: "/market-watch", label: "Market watch", hint: "Targeted market and sentiment research for your focus areas." };
const LOW: Routine = { cmd: "/low-cap", label: "Low-capacity mode", hint: "The depleted-day plan and recovery sequence." };

/** The commands worth running from each tab (keyed by briefing kind, or the page's name). */
export const ROUTINES: Record<string, Routine[]> = {
  shape: [BOD, EOD, { cmd: "/depth-block", label: "Start a deep-work block", hint: "Launch ritual before focused work." }, { cmd: "/depth-pause", label: "Pause the block", hint: "Records progress and marks the current window." }, LOW],
  week: [BOW, EOW, { cmd: "/slow-check", label: "Read the sprint", hint: "Reads the current sprint note." }, { cmd: "/bom", label: "Monthly check-in", hint: "Light status pass on long-term plans." }, { cmd: "/boq", label: "Quarterly review", hint: "Deep reset; protect 45-60 minutes." }],
  backlog: [{ cmd: "/backlog-triage", label: "Triage the backlog", hint: "Eisenhower then GAIN filter over 30 - Backlog." }, { cmd: "/align", label: "Check knowledge against action", hint: "Audits whether your actions match what you've learned." }],
  countdowns: [{ cmd: "/csc-schedule", label: "Add a School schedule", hint: "Parses a chunk of the School schedule into Upcoming Events and daily notes." }, BOW],
  rhythm: [{ cmd: "/haid", label: "How am I doing?", hint: "Energy and performance trend check." }, { cmd: "/journal", label: "Open a journal entry", hint: "Freeform entry saved to the vault." }, LOW],
  news: [NEWS, MARKET],
  signals: [NEWS, MARKET],
  leads: [{ cmd: "/leads", label: "Scan for leads", hint: "Scans the Automation Leads feeds, ranks them, writes today's note." }],
  saved: [
    { cmd: "/inbox-triage", label: "Triage the vault inbox", hint: "Routes everything in 00 - Inbox with the two-matrix filter." },
    { cmd: "/yt-wisdom", label: "Save a YouTube video", hint: "Extracts wisdom from a video into a source note.", url: "Paste a YouTube link" },
    { cmd: "/substack-wisdom", label: "Save a Substack post", hint: "Extracts wisdom from a post into a source note.", url: "Paste a Substack link" },
  ],
  zotero: [],
};

/** Buttons that run the routines that belong on this tab. Each starts a new chat and sends the command. */
export default function RoutineBar({ tab }: { tab: string }) {
  const run = useContext(RunContext);
  const [open, setOpen] = useState<string | null>(null);
  const [url, setUrl] = useState("");
  const list = ROUTINES[tab] ?? [];
  if (!list.length) return null;
  return (
    <div className="rt-bar" role="group" aria-label="Run in Loki">
      <span className="rt-title">Run in Loki</span>
      {list.map((r) =>
        r.url ? (
          open === r.cmd ? (
            <span key={r.cmd} className="rt-url">
              <input value={url} autoFocus placeholder={r.url} onChange={(e) => setUrl(e.target.value)} onKeyDown={(e) => e.key === "Enter" && /^https?:\/\//i.test(url.trim()) && (run(`${r.cmd} ${url.trim()}`), setOpen(null), setUrl(""))} />
              <button type="button" className="loki-chipbtn" disabled={!/^https?:\/\//i.test(url.trim())} onClick={() => { run(`${r.cmd} ${url.trim()}`); setOpen(null); setUrl(""); }}>Run</button>
              <button type="button" className="loki-chipbtn" onClick={() => setOpen(null)}>Cancel</button>
            </span>
          ) : (
            <button key={r.cmd} type="button" className="loki-chipbtn rt-btn" title={r.hint} onClick={() => setOpen(r.cmd)}>▶ {r.label} <em>{r.cmd}</em></button>
          )
        ) : (
          <button key={r.cmd} type="button" className="loki-chipbtn rt-btn" title={r.hint} onClick={() => run(r.cmd)}>▶ {r.label} <em>{r.cmd}</em></button>
        ),
      )}
    </div>
  );
}
