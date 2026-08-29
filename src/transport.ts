import { invoke, isTauri } from "@tauri-apps/api/core";

export type Turn = { role: "user" | "assistant"; content: string };

/**
 * Same UI, two front doors: inside the Tauri desktop app, calls go straight to
 * the Rust core in-process via IPC. In a plain browser (the standalone web
 * deployment, served by the `loki-server` binary), the exact same calls go over
 * HTTP to that same core. Nothing above this file needs to know which one it's
 * talking to.
 */

async function sendMessageTauri(message: string): Promise<string> {
  return invoke<string>("send_message", { message });
}

async function getHistoryTauri(): Promise<Turn[]> {
  return invoke<Turn[]>("get_history");
}

async function sendMessageWeb(message: string): Promise<string> {
  const res = await fetch("/api/message", {
    method: "POST",
    headers: { "Content-Type": "application/json" },
    body: JSON.stringify({ message }),
  });
  if (!res.ok) throw new Error(await res.text());
  return res.json();
}

async function getHistoryWeb(): Promise<Turn[]> {
  const res = await fetch("/api/history");
  if (!res.ok) throw new Error(await res.text());
  return res.json();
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
  const res = await fetch(`/api/config/${section}`);
  if (!res.ok) throw new Error(await res.text());
  return res.json();
}

async function saveLlmConfigWeb(section: string, input: Record<string, unknown>): Promise<void> {
  const res = await fetch(`/api/config/${section}`, {
    method: "POST",
    headers: { "Content-Type": "application/json" },
    body: JSON.stringify(input),
  });
  if (!res.ok) throw new Error(await res.text());
}

export const getLlmConfig = isTauri() ? getLlmConfigTauri : getLlmConfigWeb;
export const saveLlmConfig = isTauri() ? saveLlmConfigTauri : saveLlmConfigWeb;
