# Loki UI rules

Every Loki page follows these rules. They come from the Segmented Layout plan (vault: `40 - Projects/Loki/Loki — Segmented Layout (Plan).md`, 15 Dec 2026) and are written for an AuDHD user (ASD level 1 + ADHD). When a change would break one, say so and ask first.

## The rules

1. **One job per page, said in its first line.** The top of a page answers "what is this for?" in plain words, then shows the one thing to do here. (Single primary action; ADHD task-initiation cost.)
2. **About four blocks on first view.** Before scrolling, a page shows no more than about 4 distinct blocks (cards, charts, filter panels). Everything else is folded, on a tab, or behind "Show more". (Cowan's 4 ± 1 working-memory chunks; progressive disclosure.)
3. **Summary first, detail on request.** Lead with a sentence or one number that says what matters ("7 items have no next action"). KPI rows of 6 tiles become one line, with detail in a fold.
4. **Things stay where they are.** The same element is always in the same place. Nothing jumps when data loads: reserve the space, or show a skeleton. (Predictability for the ASD side.)
   - **Layout A** (`?layout=a`): a fixed left menu, top to bottom: Chat (with its recent chats under it while on Chat), Tasks, Today, then the spaces in fixed order (Home lab, Money, Fitness, Library, Meetings, Mail, News), and a footer with server health, last backup and Settings. A fixed right panel: Tasks (Needs you / Working / Done) beside Chat, the space's own panel beside a space. Each space page has the same two tabs, Overview then "<Space> chat", and its chat stays inside the space page. On a phone the menu and panel give way to a bottom tab bar: Chat, Tasks, Today, Spaces.
   - **Classic layout** (available with ?layout=classic; Layout A is the default since 2026-12-21): the six spaces in fixed order across the top, the Conversations drawer on the left, tabs in fixed order, primary action top-right on a computer and at the bottom on a phone.
5. **Plain labels, always visible.** Text with icons, never icon-only navigation. Use words a person would say ("Needs you", not "Queue"); no jargon codes in headers.
6. **No alarm styling for ordinary state.** Red is for real failures only (a service down, a failed save). Overdue, missed and not-done items use neutral or amber styling, never "late"/"failed" wording. No count badges on navigation; a small dot at most. (RSD; `feedback_no_alarmist_framing`.)
7. **Every "not now" is free.** Anything that asks for action offers a no-cost way out (Not now, Move to tomorrow, Hide) that never records a failure. (Autonomy-supportive; `feedback_autonomy_supportive_systems`.)
8. **Time is visible where plans are.** Pages about the day or week show the current time and what's next. (ADHD time blindness.)
9. **Opt-in density.** Dense views stay available behind one switch ("Show everything", "Board", "All columns") and remember the choice. Calm is the default; dense is never removed.
10. **Keep the character.** The circuit/root edge art, the mono uppercase headers and the green glow stay. Calm comes from fewer *competing things in the middle*, not from a blank screen.
11. **Motion only for meaning.** No looping animation in the content area. Transitions under 200 ms; respect `prefers-reduced-motion`.
12. **Phone is first-class.** Every page is checked at 390 px wide: no horizontal scroll, tap targets at least 40 px, and the primary action reachable with a thumb.

## Shared pieces

- `Kpis` (src/dash.tsx) renders as one summary line, not tiles; zero counts are hidden. Use it for headline numbers.
- Mail cards: View · Gmail · Archive visible; everything else under "More".

- `Summary` (in `src/dash.tsx`): one line of clickable counts, used instead of a row of KPI tiles.
- `Details` (in `src/dash.tsx`): the fold for secondary parts; it remembers being open per page.
- Every briefing page uses `Shell` in `src/dashboards.tsx`. The routine buttons ("Run in Loki") sit at the bottom, and there is no Home button, because the rail covers it.

## How a change is checked

- Count the blocks on first view at 1366×900 and at 390×844 (rule 2).
- Search the diff for `--bad`, `red` and words like *overdue / failed / late / missed* (rule 6).
- Headless screenshots at both sizes go to the owner before any deploy, unless he has already said "deploy".

## Page by page (what each needs, done in space order)

| Space | Page | Now | Change |
| --- | --- | --- | --- |
| Now | Overview | Done 15 Dec | — |
| Now | Day note | Done 16 Dec (Plan / Tasks / Close-out parts; close-out opens from 1600) | Tabs or folds: Plan (Today's 3, Focus Windows) · Tasks · Captures · Close-out; open the part that matches the time of day |
| Now | Needs you | Done 15 Dec (one in focus + short list) | One item in focus with Done / Not now; the rest as a compact list |
| Now | Meeting | Done 16 Dec (past meetings collapse after 5) | Vocab folded (already); past meetings collapsed after 5 |
| Now | Fitness | Done 16 Dec (Next up + energy line first; PR board) | Lead with "next session" and one line on energy; charts in a fold |
| Plan | Week | Done 15 Dec (summary, goal, active; rest folded) | Goal and sprint progress first; day-by-day as a fold |
| Plan | Backlog | Done 15 Dec | One summary line ("57 items · 1 active · 7 need a next action"), search plus Area chips, cards. Charts, KPIs and full filters behind "Details" |
| Plan | Routines | Done 16 Dec (Right now card: BOD before 1100, EOD after; BOW Mon, EOW weekend, BOM/BOQ first week) | Show the routine that fits the time of day first |
| Ask | Chat | Done 15 Dec (model, usage, context behind Options; busy warning stays) | Engine, context and tools behind one "Options" button; the transcript and the box are the page |
| Mail | Mail | Done 15 Dec (summary, details folded, 40 at a time) | Lead with "N need action" as a list; stats folded |
| Know | Library | Done 16 Dec (checked at 390 px) | Fine as is; check the phone width |
| Know | News | Done 15 Dec (Globe/List toggle, remembered; filters, day picker and charts folded) | Globe *or* list (a toggle), the date picker folded until tapped |
| Know | Zotero / Trends / Weather | Done 15 Dec (KPI tiles are now one summary line app-wide) | Summary line first, tables folded |
| Systems | Network / Breach Watch / Workflows / Improve / Settings | Done 15 Dec (status line first on Breach Watch and Improve; older days, rules in force and run charts folded) | One status line ("All quiet" / "1 new alert") first; detail below. Amber, not red, unless something is actually down |
