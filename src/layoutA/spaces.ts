import type { Briefing, NeedsYou } from "../transport";

/** Layout A (Dec 2026): one space per tool. A space opens the tool's existing page, keeps its own conversation and
 *  shows a side panel for the tool. The order here is the order in the menu and on the phone's Spaces sheet. */
export type SpaceA = {
  key: string;
  label: string;
  icon: string;
  /** The briefing kind whose `pill` is shown as the space's status, when the server provides one. */
  kind?: Briefing["kind"];
  /** The existing page this space opens. */
  page: { route: "brief"; slug: string } | { route: "fitness" } | { route: "library" } | { route: "meeting" } | { route: "maildash" } | { route: "newsdash" };
  /** Short context put in front of the first message of the space's conversation. */
  scope: string;
  /** The space's chat stays on the local model (its first message is /exit). */
  local?: boolean;
};

export const SPACES_A: SpaceA[] = [
  { key: "homelab", label: "Home lab", icon: "network", kind: "network", page: { route: "brief", slug: "network" }, scope: "home lab: servers, network, backups and security" },
  { key: "money", label: "Money", icon: "trends", kind: "finance", page: { route: "brief", slug: "finance" }, scope: "money: budget, accounts and spending", local: true },
  { key: "fitness", label: "Fitness", icon: "fitness", kind: "rhythm", page: { route: "fitness" }, scope: "fitness: training, sessions and records" },
  { key: "library", label: "Library", icon: "library", page: { route: "library" }, scope: "library: reading and saved sources" },
  { key: "meetings", label: "Meetings", icon: "meeting", page: { route: "meeting" }, scope: "meetings: recordings and notes" },
  { key: "mail", label: "Mail", icon: "mail", kind: "mail", page: { route: "maildash" }, scope: "mail: the inbox and what needs a reply", local: true },
  { key: "news", label: "News", icon: "news", kind: "news", page: { route: "newsdash" }, scope: "news: today's stories and topics" },
];

export const spaceByKey = (k: string) => SPACES_A.find((s) => s.key === k) ?? null;

export const briefingOf = (data: NeedsYou | null, kind?: Briefing["kind"]) => (kind ? data?.briefings?.find((b) => b.kind === kind) ?? null : null);

/** A space's one-word status: the briefing's pill ("quiet", "check", "3 new"), or nothing when there is none. */
export function spaceStatus(data: NeedsYou | null, sp: SpaceA): { text: string; tone: "ok" | "warn" | "bad" | "dim" } | null {
  const b = briefingOf(data, sp.kind);
  if (!b || !b.pill) return null;
  const fail = b.rows.some((r) => r.status === "fail");
  const warn = b.rows.some((r) => r.status === "warn");
  return { text: b.pill, tone: fail ? "bad" : warn ? "warn" : "ok" };
}

/** The home lab's last-backup line ("Mon 2026-12-21 03:41 — ok"), from the network briefing's backup row. */
export function lastBackup(data: NeedsYou | null): { text: string; ok: boolean } | null {
  const row = briefingOf(data, "network")?.rows.find((r) => /^backup/i.test(r.head));
  if (!row) return null;
  return { text: row.text.replace(/^last run\s*/i, ""), ok: !/check|fail/i.test(row.text) };
}

/** Each space remembers its own conversation, so its chat stays on its topic. */
export const scopeKey = (k: string) => `loki.space.${k}.session`;
export const scopeSession = (k: string) => localStorage.getItem(scopeKey(k));
export const setScopeSession = (k: string, id: string) => localStorage.setItem(scopeKey(k), id);
/** Whether the space's conversation has had its first (scope-setting) message. */
export const scopeStarted = (k: string) => localStorage.getItem(`loki.space.${k}.started`) === "1";
export const markScopeStarted = (k: string) => localStorage.setItem(`loki.space.${k}.started`, "1");

/** Which layout is on. `?layout=a` or `?layout=classic` switches and is remembered; classic stays the default. */
export function useLayoutChoice(): "a" | "classic" {
  const q = new URLSearchParams(window.location.search).get("layout");
  if (q === "a" || q === "classic") localStorage.setItem("loki.layout", q);
  return localStorage.getItem("loki.layout") === "classic" ? "classic" : "a";
}
