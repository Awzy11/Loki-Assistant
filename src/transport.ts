import { invoke, isTauri } from "@tauri-apps/api/core";

export type Turn = { role: "user" | "assistant"; content: string };
export type ChatResult = { reply: string; inRoutineMode: boolean };
export type HistoryResult = { turns: Turn[]; inRoutineMode: boolean };

/**
 * Same UI, two front doors: inside the Tauri desktop app, calls go straight to
 * the Rust core in-process via IPC. In a plain browser (the standalone web
 * deployment, served by the `loki-server` binary), the exact same calls go over
 * HTTP to that same core. Nothing above this file needs to know which one it's
 * talking to.
 *
 * Both now go through the v1 (Routine Mode-capable) path — `send_message_v1`/
 * `get_history_v1` on Tauri, `/api/v1/chat`/`/api/v1/history` on the web. The
 * legacy `sendMessageTauri`/`sendMessageWeb`-shaped single-conversation API is
 * gone from here; Routine Mode needs a real session_id either way, so there's no
 * reason to keep two code paths where "Loki's actual chat UI" is one of them.
 *
 * Session id persistence: kept in `localStorage` (`loki_session_id`) so a page
 * reload — much more likely in the browser than a desktop-app restart — doesn't
 * silently orphan a conversation mid-routine. Chat *history* still isn't
 * persisted across restarts (a separate, pre-existing gap — see README "Known
 * gaps") — this only keeps the session_id itself so `--resume`-backed Routine
 * Mode conversations survive a reload; ordinary local-model chat continuing on
 * the same id is a harmless side effect, not the point.
 */

const SESSION_STORAGE_KEY = "loki_session_id";
const TOKEN_STORAGE_KEY = "loki_api_token";

let sessionId: string | null = null;
try {
  sessionId = localStorage.getItem(SESSION_STORAGE_KEY);
} catch {
  // localStorage can throw in some contexts (private browsing, disabled storage) —
  // fall back to in-memory-only session tracking rather than breaking the app.
}

function rememberSessionId(id: string) {
  sessionId = id;
  try {
    localStorage.setItem(SESSION_STORAGE_KEY, id);
  } catch {
    // Same fallback as above — losing persistence is fine, losing the app isn't.
  }
}

/** Only used by the web transport — Tauri IPC needs no token (see transport.ts's module doc). */
export function getStoredApiToken(): string {
  try {
    return localStorage.getItem(TOKEN_STORAGE_KEY) ?? "";
  } catch {
    return "";
  }
}

export function setStoredApiToken(token: string) {
  try {
    localStorage.setItem(TOKEN_STORAGE_KEY, token.trim());
  } catch {
    // Best-effort — see the localStorage try/catches above.
  }
}

async function sendMessageTauri(message: string): Promise<ChatResult> {
  const res = await invoke<{ session_id: string; reply: string; in_routine_mode: boolean }>("send_message_v1", {
    sessionId: sessionId ?? undefined,
    message,
  });
  rememberSessionId(res.session_id);
  return { reply: res.reply, inRoutineMode: res.in_routine_mode };
}

async function getHistoryTauri(): Promise<HistoryResult> {
  if (!sessionId) return { turns: [], inRoutineMode: false };
  const res = await invoke<{ turns: Turn[]; in_routine_mode: boolean }>("get_history_v1", { sessionId });
  return { turns: res.turns, inRoutineMode: res.in_routine_mode };
}

async function sendMessageWeb(message: string): Promise<ChatResult> {
  const token = getStoredApiToken();
  if (!token) {
    throw new Error(
      "No Loki API token set — open Settings and paste the token from ~/.config/loki/api_token on the machine running loki-server.",
    );
  }
  const res = await fetch("/api/v1/chat", {
    method: "POST",
    headers: { "Content-Type": "application/json", Authorization: `Bearer ${token}` },
    body: JSON.stringify({ session_id: sessionId ?? undefined, message }),
  });
  if (!res.ok) throw new Error(await res.text());
  const body = await res.json();
  rememberSessionId(body.session_id);
  return { reply: body.reply, inRoutineMode: body.in_routine_mode };
}

async function getHistoryWeb(): Promise<HistoryResult> {
  if (!sessionId) return { turns: [], inRoutineMode: false };
  const token = getStoredApiToken();
  if (!token) return { turns: [], inRoutineMode: false };
  const res = await fetch(`/api/v1/history?session_id=${encodeURIComponent(sessionId)}`, {
    headers: { Authorization: `Bearer ${token}` },
  });
  if (!res.ok) throw new Error(await res.text());
  const body = await res.json();
  return { turns: body.turns, inRoutineMode: body.in_routine_mode };
}

export const sendMessage = isTauri() ? sendMessageTauri : sendMessageWeb;
export const getHistory = isTauri() ? getHistoryTauri : getHistoryWeb;

/** A `[llm]`/`[embedding]` backend as read back from config.toml + the encrypted secrets
 * file — `has_api_key` tells you whether one is set without ever exposing it. */
export type PublicBackend = {
  vendor: string;
  has_api_key: boolean;
  [field: string]: string | number | boolean;
};

async function getLlmConfigTauri(section: string): Promise<PublicBackend | null> {
  return invoke<PublicBackend | null>("get_llm_config", { section });
}

async function saveLlmConfigTauri(section: string, input: Record<string, unknown>): Promise<void> {
  return invoke<void>("save_llm_config", { section, input });
}

async function getLlmConfigWeb(section: string): Promise<PublicBackend | null> {
  const res = await fetch(`/api/config/${section}`, { headers: authHeaderIfPresent() });
  if (!res.ok) throw new Error(await res.text());
  return res.json();
}

async function saveLlmConfigWeb(section: string, input: Record<string, unknown>): Promise<void> {
  const res = await fetch(`/api/config/${section}`, {
    method: "POST",
    headers: { "Content-Type": "application/json", ...authHeaderIfPresent() },
    body: JSON.stringify(input),
  });
  if (!res.ok) throw new Error(await res.text());
}

/** `/api/config/*` has required bearer-token auth since before Routine Mode existed — this
 * was already true, just never wired up on the web frontend (Tauri never needed it, since
 * `get_llm_config`/`save_llm_config` call `config_api` directly, bypassing HTTP entirely).
 * Returns `{}` rather than throwing when no token is set yet, so Settings can still render
 * its "no token" state instead of crashing on load. */
function authHeaderIfPresent(): Record<string, string> {
  const token = getStoredApiToken();
  return token ? { Authorization: `Bearer ${token}` } : {};
}

export const getLlmConfig = isTauri() ? getLlmConfigTauri : getLlmConfigWeb;
export const saveLlmConfig = isTauri() ? saveLlmConfigTauri : saveLlmConfigWeb;

/** Mirrors Rust's `ClaudeConfig` (`src-tauri/src/config.rs`). */
export type ClaudeConfig = {
  binary_path: string;
  timeout_secs: number;
  routine_working_dir: string | null;
};

async function getClaudeConfigTauri(): Promise<ClaudeConfig> {
  return invoke<ClaudeConfig>("get_claude_config");
}

async function saveClaudeConfigTauri(input: ClaudeConfig): Promise<void> {
  return invoke<void>("save_claude_config", { input });
}

async function getClaudeConfigWeb(): Promise<ClaudeConfig> {
  const res = await fetch("/api/config/claude", { headers: authHeaderIfPresent() });
  if (!res.ok) throw new Error(await res.text());
  return res.json();
}

async function saveClaudeConfigWeb(input: ClaudeConfig): Promise<void> {
  const res = await fetch("/api/config/claude", {
    method: "POST",
    headers: { "Content-Type": "application/json", ...authHeaderIfPresent() },
    body: JSON.stringify(input),
  });
  if (!res.ok) throw new Error(await res.text());
}

export const getClaudeConfig = isTauri() ? getClaudeConfigTauri : getClaudeConfigWeb;
export const saveClaudeConfig = isTauri() ? saveClaudeConfigTauri : saveClaudeConfigWeb;
