import { useEffect, useRef, useState } from "react";
import { Markdown } from "../../Blocks";
import type { Block, PermissionBlock } from "../../transport";
import { SpeechQueue, VOICE_MARK, VoiceMic, sentences, speakableText, voiceTranscribe, warmVoice } from "./voice";

/** Live voice mode: talk, Loki answers out loud as its reply streams in, talk over it to
 * interrupt. Everything runs on your own machines (browser → your Loki server → a speech box running Whisper and Kokoro).
 * Hands-free by default; switch to hold-to-talk for noisy rooms or a phone on speaker. */

type Phase = "starting" | "listening" | "hearing" | "transcribing" | "thinking" | "speaking" | "error";

const YES = /^(yes|yeah|yep|yup|sure|ok(ay)?|allow|approve[d]?|go ahead|do it|please do|affirmative)\b/i;
const NO = /^(no|nope|nah|deny|don'?t|do not|stop|cancel|negative)\b/i;
const LEAVE = /^(exit|leave|close|end) voice( mode)?\b|^(goodbye|good bye|bye) loki\b/i;
// Whisper invents these on silence or breath noise; never send them as a message.
const NOISE = /^(you|thank you\.?|thanks( for watching)?\.?|bye\.?|\.+|uh+|um+|hmm+|mm+)$/i;

export interface VoiceModeProps {
  busy: boolean;
  live: Block[] | null;
  /** The newest assistant reply in history and its index. */
  lastAssistant: { index: number; text: string } | null;
  historyLength: number;
  send: (text: string) => void;
  stop: () => void;
  answer: (id: string, allow: boolean) => void;
  onClose: () => void;
  /** Models the user can talk to; Auto keeps voice on the local model. */
  engines?: { id: string; label: string; cloud: boolean }[];
  engine?: string;
  onEngine?: (id: string) => void;
}

const liveText = (blocks: Block[] | null) =>
  (blocks ?? []).filter((b) => b.kind === "text").map((b) => (b as { text: string }).text).join("\n\n");

const pendingPermission = (blocks: Block[] | null) =>
  (blocks ?? []).find((b): b is PermissionBlock => b.kind === "permission" && b.status === "pending") ?? null;

function shortTool(name: string) {
  const m = /^mcp__(.+?)__(.+)$/.exec(name);
  return (m ? m[2] : name).replace(/_/g, " ");
}

export default function VoiceMode(p: VoiceModeProps) {
  const [phase, setPhase] = useState<Phase>("starting");
  const [heard, setHeard] = useState("");
  const [saying, setSaying] = useState("");
  const [err, setErr] = useState<string | null>(null);
  const [handsFree, setHandsFree] = useState(() => localStorage.getItem("loki_voice_handsfree") !== "0");
  const [bargeIn, setBargeIn] = useState(() => localStorage.getItem("loki_voice_bargein") !== "0");
  // How long a pause ends your turn. Short cut people off mid-thought in the car (12/13), so the default is 1.8 s.
  const [pauseMs, setPauseMs] = useState(() => Number(localStorage.getItem("loki_voice_pause_ms")) || 1800);
  useEffect(() => {
    localStorage.setItem("loki_voice_pause_ms", String(pauseMs));
    if (mic.current) mic.current.endMs = pauseMs;
  }, [pauseMs]);
  const [level, setLevel] = useState(0);

  const mic = useRef<VoiceMic | null>(null);
  const queue = useRef<SpeechQueue | null>(null);
  // The reply being spoken: history index at send time, and how many sentences were queued.
  const turn = useRef<{ base: number; spoken: number; active: boolean; cued?: boolean } | null>(null);
  const announced = useRef<string | null>(null);
  const props = useRef(p);
  props.current = p;
  const handsFreeRef = useRef(handsFree);
  handsFreeRef.current = handsFree;
  const bargeRef = useRef(bargeIn);
  bargeRef.current = bargeIn;

  const idlePhase = () => (props.current.busy ? "thinking" : "listening");

  function say(text: string) {
    setSaying(text);
    queue.current?.push(text);
  }

  async function onUtterance(wav: Blob) {
    setPhase("transcribing");
    let text = "";
    try {
      text = await voiceTranscribe(wav);
    } catch (e) {
      setErr(e instanceof Error ? e.message : String(e));
      setPhase(idlePhase());
      return;
    }
    const clean = text.trim();
    if (!clean || clean.length < 2 || NOISE.test(clean)) {
      setPhase(idlePhase());
      return;
    }
    setHeard(clean);
    if (LEAVE.test(clean)) {
      props.current.onClose();
      return;
    }
    // An approval is waiting: the answer is yes or no, not a new message.
    const perm = pendingPermission(props.current.live);
    if (perm) {
      if (/delete|remove|trash/i.test(perm.tool)) {
        say("That one needs a tap on the screen.");
      } else if (YES.test(clean)) {
        props.current.answer(perm.id, true);
        say("Okay.");
      } else if (NO.test(clean)) {
        props.current.answer(perm.id, false);
        say("Okay, I won't.");
      } else {
        say("Say yes or no.");
      }
      setPhase("thinking");
      return;
    }
    if (props.current.busy) {
      // Talking while a reply is still running (barge-in off): queue like typed text.
      props.current.send(VOICE_MARK + clean);
      return;
    }
    turn.current = { base: props.current.historyLength, spoken: 0, active: true };
    announced.current = null;
    props.current.send(VOICE_MARK + clean);
    setPhase("thinking");
  }

  // Start the mic and the speaker once; tear both down on close.
  useEffect(() => {
    // Load the local model's prompt cache while the user is still deciding what to say.
    if ((props.current.engine ?? "auto") === "auto") void warmVoice();
    const q = new SpeechQueue({
      onStart: () => setPhase("speaking"),
      onIdle: () => {
        setSaying("");
        setPhase(props.current.busy ? "thinking" : "listening");
      },
      onError: (m) => setErr(`Couldn't speak: ${m}`),
    });
    queue.current = q;
    const m = new VoiceMic({
      onLevel: (rms, th) => {
        setLevel(Math.min(1, rms / (th * 2)));
        // While Loki talks, its own voice may leak into the mic: demand a louder voice to interrupt.
        m.thresholdBoost = q.busy ? 2.5 : 1;
        m.listening = handsFreeRef.current && (!q.busy || bargeRef.current);
      },
      onSpeechStart: () => {
        if (q.busy) {
          q.clear();
          if (props.current.busy && !pendingPermission(props.current.live)) props.current.stop();
          if (turn.current) turn.current.active = false;
        }
        setPhase("hearing");
      },
      onUtterance: (wav) => void onUtterance(wav),
    });
    mic.current = m;
    m.endMs = Number(localStorage.getItem("loki_voice_pause_ms")) || 1800;
    m.start()
      .then(() => setPhase("listening"))
      .catch((e) => {
        setPhase("error");
        setErr(
          e instanceof DOMException && e.name === "NotAllowedError"
            ? "Microphone access was blocked. Allow it for this site, then reopen voice mode."
            : `Couldn't start the microphone: ${e instanceof Error ? e.message : e}`,
        );
      });
    return () => {
      q.clear();
      m.stop();
    };
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, []);

  // Keep the screen on while voice mode is open (hands-free shouldn't need a tap to stay awake).
  // The browser drops the lock when the tab is hidden, so take it again when it comes back.
  const [awake, setAwake] = useState<boolean | null>(null);
  useEffect(() => {
    let lock: WakeLockSentinel | null = null;
    let closed = false;
    const take = async () => {
      if (closed || document.visibilityState !== "visible" || !("wakeLock" in navigator)) {
        if (!("wakeLock" in navigator)) setAwake(false);
        return;
      }
      try {
        lock = await navigator.wakeLock.request("screen");
        setAwake(true);
        lock.addEventListener("release", () => { if (!closed) setAwake(false); });
      } catch {
        setAwake(false);
      }
    };
    const onVisible = () => { if (document.visibilityState === "visible") void take(); };
    void take();
    document.addEventListener("visibilitychange", onVisible);
    return () => {
      closed = true;
      document.removeEventListener("visibilitychange", onVisible);
      void lock?.release().catch(() => {});
    };
  }, []);

  useEffect(() => {
    localStorage.setItem("loki_voice_handsfree", handsFree ? "1" : "0");
    localStorage.setItem("loki_voice_bargein", bargeIn ? "1" : "0");
  }, [handsFree, bargeIn]);

  // Speak the reply as it streams: each newly completed sentence goes to the queue.
  useEffect(() => {
    const t = turn.current;
    if (!t || !t.active) return;
    const final = !p.busy && p.lastAssistant !== null && p.lastAssistant.index >= t.base;
    const text = final ? p.lastAssistant!.text : p.busy ? liveText(p.live) : "";
    if (!text) {
      if (!p.busy && p.historyLength > t.base) t.active = false;
      return;
    }
    const all = sentences(speakableText(text, final), final);
    for (let i = t.spoken; i < all.length; i++) say(all[i]);
    t.spoken = Math.max(t.spoken, all.length);
    if (final) {
      t.active = false;
      if (all.length === 0) setPhase("listening");
    }
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, [p.live, p.busy, p.lastAssistant?.index, p.lastAssistant?.text]);

  // Tools before any words: say so once, so a silent pause doesn't feel broken.
  useEffect(() => {
    const t = turn.current;
    if (!t || !t.active || t.cued || t.spoken > 0 || !p.busy) return;
    const tool = (p.live ?? []).find((b) => b.kind === "tool");
    if (tool && !liveText(p.live).trim()) {
      t.cued = true;
      say("One moment, checking.");
    }
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, [p.live, p.busy]);

  // Announce a pending approval once.
  useEffect(() => {
    const perm = pendingPermission(p.live);
    if (!perm || announced.current === perm.id) return;
    announced.current = perm.id;
    const what = shortTool(perm.tool);
    say(/delete|remove|trash/i.test(perm.tool) ? `I need your OK on screen to ${what}.` : `Can I ${what}? Say yes or no.`);
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, [p.live]);

  useEffect(() => {
    if (phase === "listening" && p.busy) setPhase("thinking");
    if (phase === "thinking" && !p.busy && !queue.current?.busy) setPhase("listening");
  }, [p.busy, phase]);

  const reply = p.busy ? liveText(p.live) : turn.current === null ? "" : p.lastAssistant?.text ?? "";
  const label: Record<Phase, string> = {
    starting: "Starting the microphone…",
    listening: handsFree ? "Listening — just talk" : "Hold the button to talk",
    hearing: "Hearing you…",
    transcribing: "Got it…",
    thinking: "Thinking…",
    speaking: bargeIn && handsFree ? "Speaking — talk to interrupt" : "Speaking",
    error: "Voice mode can't start",
  };
  const perm = pendingPermission(p.live);

  return (
    <div className="loki-voice" role="dialog" aria-label="Voice mode">
      <div className="loki-voice-top">
        <span className="loki-voice-title">Voice</span>
        <label><input type="checkbox" checked={handsFree} onChange={(e) => setHandsFree(e.target.checked)} /> Hands-free</label>
        <label><input type="checkbox" checked={bargeIn} disabled={!handsFree} onChange={(e) => setBargeIn(e.target.checked)} /> Talk to interrupt</label>
        <label title="How long you can pause before Loki takes it as the end of what you're saying">Pause
          <select className="loki-voice-engine" value={pauseMs} onChange={(e) => setPauseMs(Number(e.target.value))} aria-label="Pause before Loki replies">
            <option value={1000}>Short (1 s)</option>
            <option value={1800}>Normal (1.8 s)</option>
            <option value={3000}>Long (3 s)</option>
          </select>
        </label>
        {p.engines && p.engines.length > 0 && p.onEngine && (
          <select className="loki-voice-engine" value={p.engine ?? "auto"} onChange={(e) => p.onEngine!(e.target.value)} aria-label="Model for voice">
            {p.engines.map((en) => (
              <option key={en.id} value={en.id}>{en.id === "auto" ? "Auto (Chief of Staff)" : en.label.replace(" (Loki's loop)", "")}{en.cloud ? " ☁" : ""}</option>
            ))}
          </select>
        )}
        <button type="button" className="loki-voice-close" onClick={p.onClose} aria-label="Leave voice mode">✕</button>
      </div>
      <div className={`loki-voice-orb ${phase}`} style={{ ["--lvl" as string]: String(level) }} aria-live="polite">
        <div className="ring" />
        <div className="core" />
      </div>
      <div className="loki-voice-phase">{label[phase]}</div>
      {err && <div className="loki-voice-err">{err} <button type="button" onClick={() => setErr(null)}>dismiss</button></div>}
      {heard && <div className="loki-voice-heard">“{heard}”</div>}
      {saying && <div className="loki-voice-saying">{saying}</div>}
      {perm && (
        <div className="loki-voice-perm">
          <span>Loki wants to <b>{shortTool(perm.tool)}</b></span>
          <button type="button" onClick={() => p.answer(perm.id, true)}>Allow</button>
          <button type="button" onClick={() => p.answer(perm.id, false)}>Deny</button>
        </div>
      )}
      {reply && <div className="loki-voice-reply"><Markdown text={reply} /></div>}
      <div className="loki-voice-controls">
        {!handsFree && (
          <button
            type="button"
            className="loki-voice-ptt"
            onPointerDown={(e) => {
              (e.target as HTMLElement).setPointerCapture?.(e.pointerId);
              queue.current?.clear();
              if (mic.current) mic.current.forced = true;
            }}
            onPointerUp={() => mic.current?.release()}
            onPointerCancel={() => mic.current?.release()}
          >
            Hold to talk
          </button>
        )}
        {(p.busy || phase === "speaking") && (
          <button type="button" onClick={() => { queue.current?.clear(); if (turn.current) turn.current.active = false; if (p.busy) p.stop(); }}>
            ■ Stop
          </button>
        )}
      </div>
      {awake === false && <div className="loki-ui-note">This browser won't keep the screen on by itself; set your screen timeout longer while you talk.</div>}
      <div className="loki-ui-note">Say “exit voice mode” to leave. Audio stays on your own machines{p.engine && p.engines?.find((e) => e.id === p.engine)?.cloud ? "; replies come from a cloud model" : ""}.</div>
    </div>
  );
}
