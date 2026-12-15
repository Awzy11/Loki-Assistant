/** The Meeting assistant's recorder. It lives outside any page, so recording keeps going when you move to another
 *  Loki page. A fresh MediaRecorder starts every 30 s and the previous one stops 1.5 s later, so words at a seam are heard
 *  twice and the meeting worker drops the repeat. Each chunk is uploaded as soon as it stops. */
import { useSyncExternalStore } from "react";
import { getStoredApiToken } from "./transport";

const CHUNK_MS = 30_000;
const OVERLAP_MS = 1_500;

export type RecState = {
  sessionId: number | null;
  title: string;
  startedAt: number; // ms epoch
  recording: boolean;
  sent: number;
  inFlight: number;
  error: string | null;
};

let state: RecState = { sessionId: null, title: "", startedAt: 0, recording: false, sent: 0, inFlight: 0, error: null };
const subs = new Set<() => void>();
const set = (p: Partial<RecState>) => {
  state = { ...state, ...p };
  subs.forEach((f) => f());
};

let stream: MediaStream | null = null;
let timer: number | null = null;
let seq = 0;
let live: MediaRecorder[] = [];
let wake: { release: () => Promise<void> } | null = null;

export const meetingApi = (path: string, init: RequestInit = {}) =>
  fetch(`/api/v1/meeting/${path}`, { ...init, headers: { ...(init.headers ?? {}), Authorization: `Bearer ${getStoredApiToken()}` } }).then(async (r) => {
    if (!r.ok) throw new Error((await r.text()) || `${r.status}`);
    return r;
  });

function mime() {
  for (const m of ["audio/webm;codecs=opus", "audio/webm", "audio/mp4", "audio/ogg;codecs=opus"]) if (MediaRecorder.isTypeSupported(m)) return m;
  return "";
}

function startPiece() {
  if (!stream || state.sessionId === null) return;
  const sid = state.sessionId;
  const n = seq++;
  const t0 = (Date.now() - state.startedAt) / 1000;
  const parts: Blob[] = [];
  const type = mime();
  const rec = new MediaRecorder(stream, type ? { mimeType: type } : undefined);
  rec.ondataavailable = (e) => e.data.size && parts.push(e.data);
  rec.onstop = () => {
    live = live.filter((r) => r !== rec);
    const t1 = (Date.now() - state.startedAt) / 1000;
    const blob = new Blob(parts, { type: rec.mimeType || "audio/webm" });
    const form = new FormData();
    form.append("file", blob, `chunk-${n}.webm`);
    form.append("seq", String(n));
    form.append("t0", t0.toFixed(2));
    form.append("t1", t1.toFixed(2));
    set({ inFlight: state.inFlight + 1 });
    meetingApi(`sessions/${sid}/chunk`, { method: "POST", body: form })
      .then(() => set({ sent: state.sent + 1, error: null }))
      .catch((e) => set({ error: `A chunk didn't upload: ${String(e).slice(0, 120)}` }))
      .finally(() => set({ inFlight: state.inFlight - 1 }));
  };
  rec.start();
  live.push(rec);
}

function rotate() {
  const old = live[live.length - 1];
  startPiece();
  if (old) window.setTimeout(() => old.state !== "inactive" && old.stop(), OVERLAP_MS);
}

export async function startMeeting(packId: number, title: string, vocab?: string) {
  if (state.recording) return;
  stream = await navigator.mediaDevices.getUserMedia({ audio: { echoCancellation: false, noiseSuppression: true, autoGainControl: true } });
  const { id } = await (await meetingApi("sessions", { method: "POST", headers: { "Content-Type": "application/json" }, body: JSON.stringify({ pack_id: packId, title, ...(vocab !== undefined ? { vocab } : {}) }) })).json();
  seq = 0;
  set({ sessionId: id, title, startedAt: Date.now(), recording: true, sent: 0, inFlight: 0, error: null });
  startPiece();
  timer = window.setInterval(rotate, CHUNK_MS);
  try {
    wake = await (navigator as unknown as { wakeLock?: { request: (t: string) => Promise<{ release: () => Promise<void> }> } }).wakeLock?.request("screen") ?? null;
  } catch {
    wake = null;
  }
  return id as number;
}

export async function stopMeeting() {
  if (!state.recording || state.sessionId === null) return;
  const sid = state.sessionId;
  if (timer !== null) window.clearInterval(timer);
  timer = null;
  live.forEach((r) => r.state !== "inactive" && r.stop());
  stream?.getTracks().forEach((t) => t.stop());
  stream = null;
  void wake?.release().catch(() => {});
  wake = null;
  set({ recording: false });
  // wait for the last uploads before telling the worker to finish the session
  for (let i = 0; i < 120 && state.inFlight > 0; i++) await new Promise((r) => setTimeout(r, 500));
  await meetingApi(`sessions/${sid}/stop`, { method: "POST" }).catch(() => {});
}

export function useMeetingRecorder(): RecState {
  return useSyncExternalStore(
    (f) => {
      subs.add(f);
      return () => subs.delete(f);
    },
    () => state,
  );
}
