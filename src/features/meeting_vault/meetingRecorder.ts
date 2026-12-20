/** The Meeting assistant's recorder. It lives outside any page, so recording keeps going when you move to another
 *  Loki page. A fresh MediaRecorder starts every 30 s and the previous one stops 1.5 s later, so words at a seam are heard
 *  twice and the meeting worker drops the repeat. Each chunk is uploaded as soon as it stops. */
import { useSyncExternalStore } from "react";
import { getStoredApiToken } from "../../transport";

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
  lastSentAt: number; // ms epoch of the last chunk the server accepted
  recovering: boolean; // the mic dropped and the recorder is getting it back
  vault: VaultSave | null; // the latest save of a meeting to the vault, so its result shows wherever you are
};

/** A meeting being written to the vault: `saving`, then `saved` with the note's path, or `failed` with the reason. */
export type VaultSave = { sid: number; phase: "saving" | "saved" | "failed"; path?: string; status?: string; error?: string; at: number };

let state: RecState = { sessionId: null, title: "", startedAt: 0, recording: false, sent: 0, inFlight: 0, error: null, lastSentAt: 0, recovering: false, vault: null };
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
let watchdog: number | null = null;
const AUDIO = { audio: { echoCancellation: false, noiseSuppression: true, autoGainControl: true } };

/** On 15 Dec a 96-minute recording went quiet with no error on screen: a new piece failed to start, the failure was
 *  swallowed inside the 30 s timer, and the old piece never stopped or uploaded. Now a failed start gets the mic again,
 *  a failed upload is retried, and a recording with no accepted audio for 75 s says so loudly. */
async function getMic() {
  stream?.getTracks().forEach((t) => t.stop());
  stream = await navigator.mediaDevices.getUserMedia(AUDIO);
  stream.getAudioTracks().forEach((t) => (t.onended = () => state.recording && void recover("the microphone stopped")));
}

async function recover(why: string) {
  if (!state.recording || state.recovering) return;
  set({ recovering: true, error: `Recording interrupted (${why}); getting the microphone back…` });
  live.forEach((r) => {
    try {
      if (r.state !== "inactive") r.stop();
    } catch {
      /* already dead */
    }
  });
  for (let i = 0; i < 20 && state.recording; i++) {
    try {
      await getMic();
      startPiece();
      set({ recovering: false, error: null });
      return;
    } catch (e) {
      set({ error: `Recording stopped: ${String(e).slice(0, 100)}. Retrying (${i + 1})…` });
      await new Promise((r) => setTimeout(r, 3000));
    }
  }
  set({ recovering: false, error: "Recording stopped and the microphone didn't come back. Press Stop, then Record again." });
}

function upload(sid: number, form: FormData, tries = 0) {
  set({ inFlight: state.inFlight + 1 });
  meetingApi(`sessions/${sid}/chunk`, { method: "POST", body: form })
    .then(() => set({ sent: state.sent + 1, lastSentAt: Date.now(), error: state.recovering ? state.error : null }))
    .catch((e) => {
      if (tries < 4) window.setTimeout(() => upload(sid, form, tries + 1), 5000 * (tries + 1));
      else set({ error: `A piece of audio didn't upload after 5 tries: ${String(e).slice(0, 100)}` });
    })
    .finally(() => set({ inFlight: state.inFlight - 1 }));
}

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
    if (blob.size) upload(sid, form);
  };
  rec.onerror = () => void recover("the recorder hit an error");
  rec.start();
  live.push(rec);
}

function rotate() {
  if (state.recovering) return;
  const old = live[live.length - 1];
  try {
    const dead = !stream || stream.getAudioTracks().every((t) => t.readyState === "ended");
    if (dead) throw new Error("the microphone stream ended");
    startPiece();
  } catch (e) {
    void recover(String(e).replace(/^Error: /, "").slice(0, 80));
    return;
  }
  if (old) window.setTimeout(() => old.state !== "inactive" && old.stop(), OVERLAP_MS);
}

function checkAlive() {
  if (!state.recording || state.recovering) return;
  if (Date.now() - Math.max(state.lastSentAt, state.startedAt) > 75_000)
    set({ error: "No audio has reached the meeting assistant for over a minute. Check the mic; Loki is still trying." });
}

export async function startMeeting(packId: number, title: string, vocab?: string) {
  if (state.recording) return;
  await getMic();
  const { id } = await (await meetingApi("sessions", { method: "POST", headers: { "Content-Type": "application/json" }, body: JSON.stringify({ pack_id: packId, title, ...(vocab !== undefined ? { vocab } : {}) }) })).json();
  seq = 0;
  set({ sessionId: id, title, startedAt: Date.now(), recording: true, sent: 0, inFlight: 0, error: null, lastSentAt: 0, recovering: false });
  startPiece();
  timer = window.setInterval(rotate, CHUNK_MS);
  watchdog = window.setInterval(checkAlive, 15_000);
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
  if (watchdog !== null) window.clearInterval(watchdog);
  timer = watchdog = null;
  live.forEach((r) => r.state !== "inactive" && r.stop());
  stream?.getTracks().forEach((t) => t.stop());
  stream = null;
  void wake?.release().catch(() => {});
  wake = null;
  set({ recording: false, recovering: false });
  // wait for the last uploads before telling the worker to finish the session
  for (let i = 0; i < 120 && state.inFlight > 0; i++) await new Promise((r) => setTimeout(r, 500));
  await meetingApi(`sessions/${sid}/stop`, { method: "POST" }).catch(() => {});
  await saveMeetingToVault(sid);
}

/** Writes the meeting (notes, questions, transcript) to the vault's transcripts folder through Loki. Runs after Stop
 *  and from the Save to vault button; saving again updates the same note. The result stays in `state.vault`. */
export async function saveMeetingToVault(sid: number): Promise<VaultSave> {
  if (state.vault?.sid === sid && state.vault.phase === "saving") return state.vault;
  set({ vault: { sid, phase: "saving", at: Date.now() } });
  let v: VaultSave;
  try {
    const r = await fetch(`/api/v1/meeting-vault/${sid}`, { method: "POST", headers: { Authorization: `Bearer ${getStoredApiToken()}` } });
    if (!r.ok) throw new Error((await r.text()) || `error ${r.status}`);
    const j = (await r.json()) as { path: string; status: string };
    v = { sid, phase: "saved", path: j.path, status: j.status, at: Date.now() };
  } catch (e) {
    v = { sid, phase: "failed", error: e instanceof Error ? e.message : String(e), at: Date.now() };
  }
  set({ vault: v });
  return v;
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
