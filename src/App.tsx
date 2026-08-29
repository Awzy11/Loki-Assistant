import { useEffect, useRef, useState } from "react";
import { sendMessage, getHistory, type Turn } from "./transport";
import Settings from "./Settings";
import "./App.css";

function App() {
  const [view, setView] = useState<"chat" | "settings">("chat");
  const [history, setHistory] = useState<Turn[]>([]);
  const [input, setInput] = useState("");
  const [sending, setSending] = useState(false);
  const [elapsedSec, setElapsedSec] = useState(0);
  const [error, setError] = useState<string | null>(null);
  const [inRoutineMode, setInRoutineMode] = useState(false);
  const bottomRef = useRef<HTMLDivElement>(null);

  useEffect(() => {
    getHistory().then(setHistory).catch(() => {});
  }, []);

  useEffect(() => {
    bottomRef.current?.scrollIntoView({ behavior: "smooth" });
  }, [history]);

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
    setInput("");
    setError(null);
    setHistory((h) => [...h, { role: "user", content: message }]);
    setSending(true);
    try {
      const { reply, inRoutineMode: nowInRoutine } = await sendMessage(message);
      setHistory((h) => [...h, { role: "assistant", content: reply }]);
      setInRoutineMode(nowInRoutine);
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

  return (
    <main className="loki-shell">
      <header className="loki-header">
        <div className="loki-header-row">
          <h1>Loki</h1>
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
      {inRoutineMode && (
        <div className="loki-routine-banner">
          Routine mode active — talking to Claude Code directly. Type <code>/exit</code> to leave.
        </div>
      )}
      <div className="loki-messages">
        {history.length === 0 && (
          <div className="loki-empty">Ask about your vault, your backlog, or today's plan.</div>
        )}
        {history.map((turn, i) => (
          <div key={i} className={`loki-turn loki-turn-${turn.role}`}>
            <div className="loki-turn-role">{turn.role === "user" ? "You" : "Loki"}</div>
            <div className="loki-turn-content">{turn.content}</div>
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

      <form
        className="loki-input-row"
        onSubmit={(e) => {
          e.preventDefault();
          send();
        }}
      >
        <input
          autoFocus
          value={input}
          onChange={(e) => setInput(e.currentTarget.value)}
          placeholder={inRoutineMode ? "Reply to Claude, or type /exit..." : "Message Loki..."}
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
