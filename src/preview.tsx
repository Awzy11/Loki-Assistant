// Dev-only: renders the "Needs you" home with sample data (npm run dev, open /preview.html).
import { createRoot } from "react-dom/client";
import "./App.css";
import NeedsHome from "./NeedsHome";
import type { NeedsYou } from "./transport";

const sample: NeedsYou = {
  date: "2026-10-27",
  weekday: "Tue",
  state: { starting_state: "Partial", mode: "gentle", note: "Starting state Partial — a shorter list today." },
  items: [
    { id: "a1", kind: "task", title: "research project: finish the one-page ask to Col Lee", why: "One of today's 3, still open (today's note, School)", source: "Today's note", source_path: "", score: 90, when: null, next_action: "Open the draft in 6100 Research and close claim 3", blurb: "It is the one thing today that someone else is waiting on, and the 6100 block this afternoon is the natural place." },
    { id: "b2", kind: "event", title: "Call with Maj Morgan, service member Corps Software Factory", why: "In 2 days (2026-10-29), from Upcoming Events", source: "Upcoming Events", source_path: "", score: 45, when: "2026-10-29", next_action: null, blurb: null },
    { id: "c3", kind: "sprint", title: "Loki write-logging hook deploy, about an hour, test it live rather than just shipping it", why: "Active in this week's sprint (2026-W44)", source: "Week note", source_path: "", score: 50, when: null, next_action: "Make a vault write and look for the Loki Activity line", blurb: "It is already built and merged, so what is left is a quick live check." },
    { id: "d4", kind: "loki", title: "Review a fix Claude prepared for Loki", why: "Report t6acd has changes staged for your review", source: "Loki", source_path: "", score: 48, when: null, next_action: null, blurb: null },
  ],
  hidden_by_capacity: 2,
  snoozed: 1,
  focus: { current: { start: "1345", end: "1630", type: "School", what: "6100 Research: research project ask" }, next: null },
};

createRoot(document.getElementById("root")!).render(
  <NeedsHome
    preview={sample}
    initialIdx={Number(new URLSearchParams(location.search).get("i") ?? 0)}
    initialOpen={new URLSearchParams(location.search).has("open")}
    onNavigate={() => {}}
    onAsk={() => {}}
  />,
);
