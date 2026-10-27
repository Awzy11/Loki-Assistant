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
  briefings: [
    { id: "s1", kind: "shape", title: "Today's shape", blurb: "Now: 6100 Research: research project ask", pill: "3 blocks", link: null, source_path: "10 - Daily/2026-10-27.md", rows: [
      { head: "0900–1015", text: "School: School lecture", link: null }, { head: "1345–1630  ◀ now", text: "School: 6100 Research: research project ask", link: null }, { head: "1930–2100", text: "Projects: Loki buildout", link: null } ] },
    { id: "w1", kind: "week", title: "Week W44", blurb: "4/5 active · buffer 4.5h (45%) · 6 days left", pill: "This week", link: null, source_path: "20 - Weeks/2026-W44.md", rows: [
      { head: "Goal", text: "Keep a good rhythm coming out of Exercise A, and take care of myself.", link: null }, { head: "Capacity", text: "10h available · 5.5h committed · 4.5h (45%) buffer", link: null } ] },
    { id: "n1", kind: "news", title: "News digest — 2026-10-26", blurb: "Tesla dominated the feed: it stretched its Houston Robotaxi geofence into a rocket shape.", pill: "9 categories", link: "https://news.lan/", source_path: "10 - Daily/News/2026-10-26.md", rows: [
      { head: "Technology", text: "Tesla dominated the feed.", link: null }, { head: "Defense Tech", text: "AUSA 2026 set the tone.", link: null } ] },
    { id: "g1", kind: "signals", title: "Signals to watch", blurb: "Oil and rates moved sharply — WTI above $107", pill: "5 signals", link: null, source_path: "10 - Daily/News/2026-10-26.md", rows: [
      { head: "Oil and rates moved sharply", text: "WTI rose from $95.39 to $107.89.", link: "https://fred.stlouisfed.org/series/DCOILWTICO" } ] },
    { id: "l1", kind: "leads", title: "Leads — 3 hire-me, 7 fix-it", blurb: "AI agent for WhatsApp and Instagram connected to an Altegio CRM", pill: "Today's scan", link: "https://leads.lan/", source_path: "30 - Backlog/Tech/Scout Leads/2026-10-26 Leads.md", rows: [
      { head: "AI agent for WhatsApp and Instagram connected to an Altegio CRM", text: "Effort: L · Budget: unstated", link: "https://community.n8n.io/t/x" }, { head: "Pipeline", text: "5 interested · 1 replied · 316 new", link: null } ] },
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
