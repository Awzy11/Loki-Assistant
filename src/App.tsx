import { useEffect, useRef, useState } from "react";
import ReactMarkdown from "react-markdown";
import remarkGfm from "remark-gfm";
import {
  sendMessage,
  getHistory,
  captureScreenshot,
  canCaptureScreen,
  getStoredApiToken,
  getCurrentSessionId,
  getScreenClearMarker,
  setScreenClearMarker,
  newSession,
  type Turn,
} from "./transport";
import Settings from "./Settings";
import Login from "./Login";
import "./App.css";

/** Per-provider badge shown on assistant turns that carry `via` (see `Turn`'s doc comment —
 * only turns added this page session have it). `cloud: true` picks the amber cloud styling,
 * `cloud: false` the green local styling, matching the session-level banner's color scheme.
 * An unrecognized `via` value (a future BYOK vendor added to the backend before this map is
 * updated) still renders — generic cloud icon, capitalized name — rather than disappearing. */
const VIA_BADGES: Record<string, { label: string; icon: string; cloud: boolean }> = {
  claude: { label: "Claude", icon: "☁️", cloud: true },
  gemini: { label: "Gemini", icon: "☁️", cloud: true },
  anthropic: { label: "Anthropic", icon: "☁️", cloud: true },
  openai_compatible: { label: "OpenAI-compatible", icon: "☁️", cloud: true },
  ollama: { label: "Ollama", icon: "🔒", cloud: false },
  system: { label: "System", icon: "⚙️", cloud: false },
};

function viaBadge(via?: string) {
  if (!via) return null;
  const known = VIA_BADGES[via] ?? { label: via.charAt(0).toUpperCase() + via.slice(1), icon: "☁️", cloud: true };
  if (known.label === "System") return null; // toggle confirmations aren't worth badging
  return (
    <span className={`loki-via-badge ${known.cloud ? "loki-via-cloud" : "loki-via-local"}`} title={`Answered by ${known.label}`}>
      {known.icon} {known.label}
    </span>
  );
}

function App() {
  const [loggedIn, setLoggedIn] = useState(() => !!getStoredApiToken());
  const [view, setView] = useState<"chat" | "settings">("chat");
  const [history, setHistory] = useState<Turn[]>([]);
  // Turns before this index are hidden from view, not deleted — see transport.ts's
  // `getScreenClearMarker`/`setScreenClearMarker` doc comment. Purely a "don't overwhelm me
  // with a wall of scrollback" control, distinct from clearing the actual conversation.
  const [clearedCount, setClearedCount] = useState(0);
  const [input, setInput] = useState("");
  const [sending, setSending] = useState(false);
  const [elapsedSec, setElapsedSec] = useState(0);
  const [error, setError] = useState<string | null>(null);
  const [inRoutineMode, setInRoutineMode] = useState(false);
  const [forceLocal, setForceLocal] = useState(false);
  // #13 — a captured screenshot staged for the next outgoing message, or null if none.
  // "Staged, not sent yet" (rather than capturing-and-sending in one step) so you can see
  // what's about to go out and back out before it's actually attached to a turn.
  const [pendingScreenshot, setPendingScreenshot] = useState<string | null>(null);
  const [capturing, setCapturing] = useState(false);
  const [screenCaptureAvailable, setScreenCaptureAvailable] = useState(false);
  const bottomRef = useRef<HTMLDivElement>(null);
  const textareaRef = useRef<HTMLTextAreaElement>(null);

  useEffect(() => {
    getHistory()
      .then(({ turns, inRoutineMode: restored, forceLocal: restoredForceLocal }) => {
        setHistory(turns);
        // Clamp to `turns.length` in case the marker is stale (e.g. left over from a
        // session that got reset) — never hide a turn count larger than what actually exists.
        setClearedCount(Math.min(getScreenClearMarker(getCurrentSessionId()), turns.length));
        setInRoutineMode(restored);
        setForceLocal(restoredForceLocal);
      })
      .catch(() => {});
    canCaptureScreen().then(setScreenCaptureAvailable);
  }, []);

  function clearScreen() {
    setClearedCount(history.length);
    setScreenClearMarker(getCurrentSessionId(), history.length);
  }

  function showHiddenTurns() {
    setClearedCount(0);
    setScreenClearMarker(getCurrentSessionId(), 0);
  }

  // `/clear` — a real conversation reset (new session_id), not the display-only "Clear
  // screen" button above. Mirrors the sidebar plugin's `/clear`: the old session's vault log
  // is left untouched, a new one starts on the next message sent.
  function clearConversation() {
    newSession();
    setHistory([]);
    setClearedCount(0);
    setError(null);
    setInRoutineMode(false);
    setForceLocal(false);
  }

  const visibleHistory = history.slice(clearedCount);

  async function captureForNextMessage() {
    setCapturing(true);
    setError(null);
    try {
      const png = await captureScreenshot();
      if (!png) {
        setError("Couldn't capture the screen — grim may have failed. Check loki-server's logs.");
        return;
      }
      setPendingScreenshot(png);
    } finally {
      setCapturing(false);
    }
  }

  useEffect(() => {
    bottomRef.current?.scrollIntoView({ behavior: "smooth" });
  }, [history]);

  // Auto-grow the textarea to fit its content (up to a CSS-enforced max-height, past which
  // it scrolls internally) — routine-mode replies can genuinely run to several lines (EOD's
  // reflection alone asks 8 questions), and a fixed single-row box makes that miserable to
  // review before sending. Reset to "auto" first so shrinking (e.g. after clearing input)
  // isn't stuck at the tallest height it ever reached.
  useEffect(() => {
    const el = textareaRef.current;
    if (!el) return;
    el.style.height = "auto";
    el.style.height = `${el.scrollHeight}px`;
  }, [input]);

  // A visible, ticking timer while waiting — without this, a genuinely-still-working
  // 60-90s response (this model explores the vault more than Claude would before
  // answering) looks indistinguishable from a hang.
  useEffect(() => {
    if (!sending) {
      setElapsedSec(0);
      return;
    }
    const start = Date.now();
    const id = setInterval(() => setElapsedSec(Math.floor((Date.now() - start) / 1000)), 1000);
    return () => clearInterval(id);
  }, [sending]);

  async function send() {
    const message = input.trim();
    if (!message || sending) return;
    if (message.toLowerCase() === "/clear") {
      setInput("");
      clearConversation();
      return;
    }
    const images = pendingScreenshot ? [pendingScreenshot] : [];
    setInput("");
    setPendingScreenshot(null);
    setError(null);
    setHistory((h) => [...h, { role: "user", content: images.length ? `${message}\n\n📎 screenshot attached` : message }]);
    setSending(true);
    try {
      const { reply, inRoutineMode: nowInRoutine, forceLocal: nowForceLocal, via } = await sendMessage(message, images);
      setHistory((h) => [...h, { role: "assistant", content: reply, via }]);
      setInRoutineMode(nowInRoutine);
      setForceLocal(nowForceLocal);
    } catch (e) {
      const raw = String(e);
      const hint =
        raw.includes("Failed to fetch") || raw.includes("NetworkError")
          ? " — this usually means the connection dropped mid-request, not that Loki crashed. Open-ended questions can genuinely take 60-90+ seconds with this model; if it's been under a minute, try again rather than assuming something's broken."
          : "";
      setError(raw + hint);
    } finally {
      setSending(false);
    }
  }

  if (!loggedIn) {
    return <Login onSuccess={() => setLoggedIn(true)} />;
  }

  return (
    <main className="loki-shell">
      <header className="loki-header">
        <div className="loki-header-row">
          <div className="loki-brand">
            <img src="/loki.svg" alt="" className="loki-logo" width={24} height={24} />
            <h1>Loki</h1>
          </div>
          <nav className="loki-nav">
            <button
              type="button"
              className={view === "chat" ? "loki-nav-active" : ""}
              onClick={() => setView("chat")}
            >
              Chat
            </button>
            <button
              type="button"
              className={view === "settings" ? "loki-nav-active" : ""}
              onClick={() => setView("settings")}
            >
              Settings
            </button>
          </nav>
        </div>
        <span className="loki-subtitle">v0 — BYOK model layer, local-first by default</span>
      </header>

      {view === "settings" ? (
        <Settings />
      ) : (
        <>
      {forceLocal ? (
        <div className="loki-routine-banner loki-local-banner">
          Local-only mode — nothing is being sent to Claude Code. Type <code>/exit</code> to go back to Claude.
        </div>
      ) : (
        inRoutineMode && (
          <div className="loki-routine-banner">
            Talking to Claude Code by default. A pre-turn check keeps anything sensitive local automatically —
            type <code>/exit</code> to force local-only for this conversation.
          </div>
        )
      )}
      {(visibleHistory.length > 0 || clearedCount > 0) && (
        <div className="loki-screen-controls">
          {clearedCount > 0 && (
            <button type="button" className="loki-show-hidden" onClick={showHiddenTurns}>
              Show {clearedCount} earlier message{clearedCount === 1 ? "" : "s"}
            </button>
          )}
          {visibleHistory.length > 0 && (
            <button type="button" className="loki-clear-screen" onClick={clearScreen} title="Hides messages from view — doesn't delete the conversation">
              Clear screen
            </button>
          )}
        </div>
      )}
      <div className="loki-messages">
        {visibleHistory.length === 0 && clearedCount === 0 && (
          <div className="loki-empty">Ask about your vault, your backlog, or today's plan.</div>
        )}
        {visibleHistory.length === 0 && clearedCount > 0 && (
          <div className="loki-empty">Screen cleared — the conversation is still there, just hidden.</div>
        )}
        {visibleHistory.map((turn, i) => (
          <div key={clearedCount + i} className={`loki-turn loki-turn-${turn.role}`}>
            <div className="loki-turn-role">
              {turn.role === "user" ? "You" : "Loki"}
              {turn.role === "assistant" && viaBadge(turn.via)}
            </div>
            <div className="loki-turn-content">
              <ReactMarkdown remarkPlugins={[remarkGfm]}>{turn.content}</ReactMarkdown>
            </div>
          </div>
        ))}
        {sending && (
          <div className="loki-turn loki-turn-assistant loki-thinking">
            Loki is thinking… {elapsedSec}s
            {elapsedSec > 20 && <span className="loki-thinking-note"> — open-ended questions can take 60-90s+ with this model</span>}
          </div>
        )}
        {error && <div className="loki-error">Error: {error}</div>}
        <div ref={bottomRef} />
      </div>

      {pendingScreenshot && (
        <div className="loki-screenshot-pending">
          📎 Screenshot attached — will send with your next message.{" "}
          <button type="button" onClick={() => setPendingScreenshot(null)}>
            Remove
          </button>
        </div>
      )}

      <form
        className="loki-input-row"
        onSubmit={(e) => {
          e.preventDefault();
          send();
        }}
      >
        {screenCaptureAvailable && (
          <button
            type="button"
            title="Attach a screenshot of your screen to the next message"
            disabled={capturing || sending}
            onClick={captureForNextMessage}
          >
            {capturing ? "Capturing…" : "📷"}
          </button>
        )}
        <textarea
          ref={textareaRef}
          autoFocus
          rows={1}
          value={input}
          onChange={(e) => setInput(e.currentTarget.value)}
          onKeyDown={(e) => {
            // Enter sends; Shift+Enter inserts a newline (the browser does that on its own —
            // only intercept the plain-Enter case, don't preventDefault the shifted one).
            if (e.key === "Enter" && !e.shiftKey) {
              e.preventDefault();
              send();
            }
          }}
          placeholder={
            forceLocal
              ? "Local-only — type /exit to go back to Claude, or /clear for a new conversation... (Shift+Enter for a new line)"
              : "Message Loki, or type /exit to force local-only, /clear to start over... (Shift+Enter for a new line)"
          }
          disabled={sending}
        />
        <button type="submit" disabled={sending || !input.trim()}>
          Send
        </button>
      </form>
        </>
      )}
    </main>
  );
}

export default App;
