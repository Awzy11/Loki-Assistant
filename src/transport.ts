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
