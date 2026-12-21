import { meetingApi } from "../features/meeting_vault/meetingRecorder";
import { fitnessOverview, getCaptures, type NeedsYou } from "../transport";
import { briefingOf, type SpaceA } from "./spaces";

/** What a space's page shows right now, as a short labelled block put in front of each message sent from that space's
 *  chat, so the answer comes from the page and not from memory. The conversation shows only the question
 *  (see `stripPageContext`). Money sends no figures: finance stays behind the finance guard, where the local model asks
 *  before it reads the Ledger. */
const OPEN = "[Page data:";
const CLOSE = "[/Page data]";
const MAX = 6000;

export async function pageContext(sp: SpaceA, data: NeedsYou | null): Promise<string> {
  if (sp.key === "money") return "";
  const lines: string[] = [];
  const b = briefingOf(data, sp.kind);
  if (b) {
    if (b.blurb) lines.push(`${b.title}: ${b.blurb}`);
    for (const r of b.rows) {
      if (r.heading) lines.push(`## ${r.head}`);
      else lines.push(`- ${r.head}: ${r.text}${r.status && r.status !== "ok" ? ` (${r.status})` : ""}`);
    }
    const d = b.data as { beszel?: { name: string; status: string; info?: { cpu?: number; mp?: number; dp?: number } }[] } | undefined;
    for (const s of d?.beszel ?? []) {
      lines.push(`- server ${s.name}: ${s.status}, cpu ${s.info?.cpu ?? "?"}%, memory ${s.info?.mp ?? "?"}%, disk ${s.info?.dp ?? "?"}%`);
    }
  }
  try {
    if (sp.key === "fitness") {
      const ov = await fitnessOverview();
      lines.push(`Week ${ov.monday} to ${ov.sunday}, today ${ov.today}${ov.program ? `, program note ${ov.program.path}` : ", no program note"}`);
      for (const n of ov.notes) lines.push(`- ${n.date}: ${n.title.replace(/^\d{4}-\d{2}-\d{2} — /, "")} (${n.logged ? "logged" : "not logged yet"}; note ${n.path})`);
      if (!ov.notes.length) lines.push("- no sessions planned this week");
    } else if (sp.key === "library") {
      const c = await getCaptures();
      lines.push("Recent captures, newest first:");
      for (const t of (c?.items ?? []).slice(-15).reverse()) lines.push(`- ${t.replace(/^- (\[ \] )?/, "")}`);
    } else if (sp.key === "meetings") {
      const list: { id: number; title: string; started: number; ended: number | null; pending?: number }[] = await (await meetingApi("sessions")).json();
      lines.push("Meetings, newest first:");
      for (const m of list.slice(0, 15)) {
        const when = new Date(m.started * 1000).toLocaleString([], { weekday: "short", month: "short", day: "numeric", hour: "2-digit", minute: "2-digit" });
        lines.push(`- #${m.id} ${m.title || "Untitled"}, ${when}${m.ended === null ? ", still recording" : (m.pending ?? 0) > 0 ? ", notes still coming" : ""}`);
      }
    }
  } catch {
    lines.push("(Part of this page didn't load, so it's left out.)");
  }
  if (!lines.length) return "";
  const at = new Date().toLocaleString([], { weekday: "short", month: "short", day: "numeric", hour: "2-digit", minute: "2-digit" });
  let body = lines.join("\n");
  if (body.length > MAX) body = body.slice(0, MAX) + "\n…";
  return `${OPEN} the ${sp.label} page as the user sees it, ${at}. Answer from this; say so if it doesn't cover the question.]\n${body}\n${CLOSE}\n\n`;
}

/** The question without the page block, for showing in the conversation. */
export function stripPageContext(text: string): string {
  if (!text.startsWith(OPEN)) return text;
  const i = text.indexOf(CLOSE);
  return i < 0 ? text : text.slice(i + CLOSE.length).replace(/^\s+/, "");
}
