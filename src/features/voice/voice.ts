/** Live-voice plumbing for VoiceMode: a continuous mic capture with a simple energy-based voice
 * activity detector (VAD), utterances cut out as 16 kHz mono WAV, and a sentence queue that
 * plays text-to-speech audio back to back. No model or extra dependency in the browser: the
 * detector adapts to the room's noise floor, and the browser's echo cancellation keeps Loki's
 * own voice from re-triggering it on most setups. */

import { authHeaderIfPresent } from "../../transport";

export const VOICE_MARK = "🎙️ ";

const TARGET_RATE = 16000;
const FRAME_MS = 20;

export interface VadOptions {
  /** Start of speech: this many ms above the threshold. */
  startMs?: number;
  /** End of speech: this many ms below the threshold. */
  endMs?: number;
  /** Audio kept from just before speech started, so the first syllable isn't clipped. */
  prerollMs?: number;
  maxUtteranceMs?: number;
}

export interface MicEvents {
  onLevel?: (rms: number, threshold: number) => void;
  onSpeechStart?: () => void;
  onUtterance?: (wav: Blob, ms: number) => void;
}

/** Continuous capture. `listening` decides whether speech is cut into utterances; `sensitivity`
 * multiplies the threshold (raised while Loki is talking so its own voice doesn't count). */
export class VoiceMic {
  private ctx: AudioContext | null = null;
  private stream: MediaStream | null = null;
  private node: ScriptProcessorNode | null = null;
  private src: MediaStreamAudioSourceNode | null = null;
  private noise = 0.004;
  private inSpeech = false;
  private above = 0;
  private below = 0;
  private buf: Float32Array[] = [];
  private pre: Float32Array[] = [];
  private speechMs = 0;
  listening = true;
  thresholdBoost = 1;
  /** Push-to-talk: while true, everything is recorded regardless of level. */
  forced = false;
  private o: Required<VadOptions>;
  /** How long a silence ends the turn (ms). Settable while running. */
  set endMs(ms: number) { this.o.endMs = ms; }

  constructor(private ev: MicEvents, opts: VadOptions = {}) {
    this.o = { startMs: 160, endMs: 1800, prerollMs: 300, maxUtteranceMs: 60000, ...opts };
  }

  async start() {
    this.stream = await navigator.mediaDevices.getUserMedia({
      audio: { echoCancellation: true, noiseSuppression: true, autoGainControl: true, channelCount: 1 },
    });
    this.ctx = new AudioContext();
    this.src = this.ctx.createMediaStreamSource(this.stream);
    const size = 1024;
    this.node = this.ctx.createScriptProcessor(size, 1, 1);
    const rate = this.ctx.sampleRate;
    let acc: number[] = [];
    const frameLen = Math.round((rate * FRAME_MS) / 1000);
    this.node.onaudioprocess = (e) => {
      const data = e.inputBuffer.getChannelData(0);
      for (let i = 0; i < data.length; i++) {
        acc.push(data[i]);
        if (acc.length >= frameLen) {
          this.frame(Float32Array.from(acc), rate);
          acc = [];
        }
      }
    };
    this.src.connect(this.node);
    // ScriptProcessor only runs while connected to an output; route it through a muted gain.
    const mute = this.ctx.createGain();
    mute.gain.value = 0;
    this.node.connect(mute).connect(this.ctx.destination);
  }

  stop() {
    this.node?.disconnect();
    this.src?.disconnect();
    this.stream?.getTracks().forEach((t) => t.stop());
    void this.ctx?.close();
    this.ctx = this.stream = this.node = this.src = null;
  }

  /** Ends a push-to-talk recording now. */
  release() {
    this.forced = false;
    if (this.inSpeech) this.finish();
  }

  private frame(f: Float32Array, rate: number) {
    let sum = 0;
    for (let i = 0; i < f.length; i++) sum += f[i] * f[i];
    const rms = Math.sqrt(sum / f.length);
    const threshold = Math.max(0.012, this.noise * 3) * this.thresholdBoost;
    this.ev.onLevel?.(rms, threshold);
    const ds = downsample(f, rate);

    if (!this.inSpeech) {
      // Track the noise floor only when nobody is talking.
      if (rms < threshold) this.noise = this.noise * 0.97 + rms * 0.03;
      this.pre.push(ds);
      while (this.pre.length * FRAME_MS > this.o.prerollMs) this.pre.shift();
      const go = this.forced || (this.listening && rms > threshold);
      this.above = go ? this.above + FRAME_MS : 0;
      if (this.forced || this.above >= this.o.startMs) {
        this.inSpeech = true;
        this.buf = [...this.pre];
        this.pre = [];
        this.speechMs = this.above;
        this.below = 0;
        this.ev.onSpeechStart?.();
      }
      return;
    }
    this.buf.push(ds);
    this.speechMs += FRAME_MS;
    this.below = rms < threshold * 0.8 ? this.below + FRAME_MS : 0;
    if ((!this.forced && this.below >= this.o.endMs) || this.speechMs >= this.o.maxUtteranceMs) this.finish();
  }

  private finish() {
    this.inSpeech = false;
    this.above = this.below = 0;
    const ms = this.buf.length * FRAME_MS;
    const pcm = concat(this.buf);
    this.buf = [];
    if (ms >= 400) this.ev.onUtterance?.(encodeWav(pcm, TARGET_RATE), ms);
  }
}

function downsample(f: Float32Array, rate: number): Float32Array {
  if (rate === TARGET_RATE) return f;
  const ratio = rate / TARGET_RATE;
  const out = new Float32Array(Math.floor(f.length / ratio));
  for (let i = 0; i < out.length; i++) {
    const a = Math.floor(i * ratio), b = Math.min(f.length, Math.floor((i + 1) * ratio));
    let s = 0;
    for (let j = a; j < b; j++) s += f[j];
    out[i] = s / Math.max(1, b - a);
  }
  return out;
}

function concat(parts: Float32Array[]): Float32Array {
  const out = new Float32Array(parts.reduce((n, p) => n + p.length, 0));
  let o = 0;
  for (const p of parts) {
    out.set(p, o);
    o += p.length;
  }
  return out;
}

export function encodeWav(pcm: Float32Array, rate: number): Blob {
  const buf = new ArrayBuffer(44 + pcm.length * 2);
  const v = new DataView(buf);
  const w = (o: number, s: string) => [...s].forEach((c, i) => v.setUint8(o + i, c.charCodeAt(0)));
  w(0, "RIFF");
  v.setUint32(4, 36 + pcm.length * 2, true);
  w(8, "WAVE");
  w(12, "fmt ");
  v.setUint32(16, 16, true);
  v.setUint16(20, 1, true);
  v.setUint16(22, 1, true);
  v.setUint32(24, rate, true);
  v.setUint32(28, rate * 2, true);
  v.setUint16(32, 2, true);
  v.setUint16(34, 16, true);
  w(36, "data");
  v.setUint32(40, pcm.length * 2, true);
  for (let i = 0; i < pcm.length; i++) v.setInt16(44 + i * 2, Math.max(-1, Math.min(1, pcm[i])) * 0x7fff, true);
  return new Blob([buf], { type: "audio/wav" });
}

/* ── server calls ─────────────────────────────────────────────────────────── */

export async function voiceTranscribe(wav: Blob): Promise<string> {
  const res = await fetch("/api/v1/voice/stt", {
    method: "POST",
    headers: { "Content-Type": "audio/wav", ...authHeaderIfPresent() },
    body: wav,
  });
  if (!res.ok) throw new Error((await res.text()) || `speech-to-text failed (${res.status})`);
  return ((await res.json()).text as string).trim();
}

export async function voiceSpeak(text: string, signal?: AbortSignal): Promise<Blob> {
  const res = await fetch("/api/v1/voice/tts", {
    method: "POST",
    headers: { "Content-Type": "application/json", ...authHeaderIfPresent() },
    body: JSON.stringify({ text }),
    signal,
  });
  if (!res.ok) throw new Error((await res.text()) || `text-to-speech failed (${res.status})`);
  return res.blob();
}

/* ── turning a streamed markdown reply into sentences to say ─────────────── */

/** Markdown → plain spoken text: drops code and loki-ui blocks (an unclosed fence drops the
 * rest, since it's still streaming), tables, link targets and formatting marks. */
export function speakableText(md: string, final = true): string {
  const lines: string[] = [];
  let inFence = false;
  for (const line of md.split("\n")) {
    const t = line.trim();
    if (t.startsWith("```")) {
      inFence = !inFence;
      continue;
    }
    if (inFence || !t || /^\|/.test(t) || /^[-|: =]+$/.test(t)) continue;
    lines.push(
      t
        .replace(/^#{1,6}\s+/, "")
        .replace(/^[-*+]\s+/, "")
        .replace(/^\d+\.\s+/, "")
        .replace(/!\[[^\]]*\]\([^)]*\)/g, "")
        .replace(/\[([^\]]+)\]\([^)]*\)/g, "$1")
        .replace(/\[\[([^\]|]+)(\|([^\]]+))?\]\]/g, (_m, a, _b, c) => c || a)
        .replace(/[*_`~]+/g, "")
        .replace(/<[^>]+>/g, "")
        .replace(/\s+/g, " "),
    );
  }
  // A list item or heading without end punctuation still ends a spoken sentence — except a
  // last line that is still streaming in.
  const ended = final || md.endsWith("\n");
  return lines.map((l, i) => (/[.!?:;]$/.test(l) || (i === lines.length - 1 && !ended) ? l : `${l}.`)).join(" ");
}

/** Complete sentences so far; with `final`, the trailing partial sentence too. */
export function sentences(text: string, final: boolean): string[] {
  const out: string[] = [];
  const re = /[^.!?]+(?:[.!?]+["')\]]*|$)/g;
  const parts = text.match(re) ?? [];
  for (let i = 0; i < parts.length; i++) {
    const s = parts[i].trim();
    if (!s) continue;
    const complete = /[.!?]["')\]]*$/.test(s);
    if (!complete && !final && i === parts.length - 1) break;
    out.push(s);
  }
  // Merge very short pieces ("Okay.", "1.") into the next so playback isn't choppy.
  const merged: string[] = [];
  for (const s of out) {
    if (merged.length && merged[merged.length - 1].length < 25) merged[merged.length - 1] += ` ${s}`;
    else merged.push(s);
  }
  // While streaming, a merged short tail may still grow; hold it back.
  if (!final && merged.length && merged[merged.length - 1].length < 25) merged.pop();
  return merged;
}

/** Plays sentences in order; fetches the next while the current one plays. */
export class SpeechQueue {
  private q: string[] = [];
  private audio: HTMLAudioElement | null = null;
  private playing = false;
  private abort = new AbortController();
  private prefetch: Promise<Blob> | null = null;
  private generation = 0;
  constructor(private ev: { onStart?: () => void; onIdle?: () => void; onError?: (m: string) => void }) {}

  get busy() {
    return this.playing || this.q.length > 0;
  }

  push(s: string) {
    this.q.push(s);
    if (!this.playing) void this.run();
  }

  /** Stop talking now (barge-in or leaving voice mode). */
  clear() {
    this.generation++;
    this.q = [];
    this.prefetch = null;
    this.abort.abort();
    this.abort = new AbortController();
    if (this.audio) {
      this.audio.pause();
      this.audio.src = "";
    }
    const was = this.playing;
    this.playing = false;
    if (was) this.ev.onIdle?.();
  }

  private async run() {
    const gen = this.generation;
    this.playing = true;
    this.ev.onStart?.();
    while (this.q.length && gen === this.generation) {
      const text = this.q.shift()!;
      try {
        const blob = await (this.prefetch ?? voiceSpeak(text, this.abort.signal));
        this.prefetch = this.q.length ? voiceSpeak(this.q[0], this.abort.signal) : null;
        if (gen !== this.generation) return;
        await this.play(blob, gen);
      } catch (e) {
        if (gen !== this.generation) return;
        this.prefetch = null;
        this.ev.onError?.(e instanceof Error ? e.message : String(e));
      }
    }
    if (gen === this.generation) {
      this.playing = false;
      this.ev.onIdle?.();
    }
  }

  private play(blob: Blob, gen: number) {
    return new Promise<void>((resolve) => {
      const url = URL.createObjectURL(blob);
      const a = this.audio ?? new Audio();
      this.audio = a;
      const done = () => {
        URL.revokeObjectURL(url);
        a.onended = a.onerror = null;
        resolve();
      };
      a.onended = done;
      a.onerror = done;
      a.src = url;
      if (gen !== this.generation) return done();
      a.play().catch(done);
    });
  }
}

/** Asks the server to load the local model's prompt cache (voice mode just opened). Best-effort. */
export async function warmVoice(): Promise<void> {
  try {
    await fetch("/api/v1/voice/warm", { method: "POST", headers: { ...authHeaderIfPresent() } });
  } catch {
    /* a cold first reply is the only cost */
  }
}
