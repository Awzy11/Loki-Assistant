import { useEffect, useRef, useState } from "react";
import { invoke } from "@tauri-apps/api/core";
import "./App.css";

type Turn = { role: "user" | "assistant"; content: string };

function App() {
  const [history, setHistory] = useState<Turn[]>([]);
  const [input, setInput] = useState("");
  const [sending, setSending] = useState(false);
  const [error, setError] = useState<string | null>(null);
  const bottomRef = useRef<HTMLDivElement>(null);

  useEffect(() => {
    invoke<Turn[]>("get_history").then(setHistory).catch(() => {});
  }, []);

  useEffect(() => {
    bottomRef.current?.scrollIntoView({ behavior: "smooth" });
  }, [history]);

  async function send() {
    const message = input.trim();
    if (!message || sending) return;
    setInput("");
    setError(null);
    setHistory((h) => [...h, { role: "user", content: message }]);
    setSending(true);
    try {
      const reply = await invoke<string>("send_message", { message });
      setHistory((h) => [...h, { role: "assistant", content: reply }]);
    } catch (e) {
      setError(String(e));
    } finally {
      setSending(false);
    }
  }

  return (
    <main className="loki-shell">
      <header className="loki-header">
        <h1>Loki</h1>
        <span className="loki-subtitle">v0 — local, via qwen3.6:35b-a3b on the workstation</span>
      </header>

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
        {sending && <div className="loki-turn loki-turn-assistant loki-thinking">Loki is thinking…</div>}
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
          placeholder="Message Loki..."
          disabled={sending}
        />
        <button type="submit" disabled={sending || !input.trim()}>
          Send
        </button>
      </form>
    </main>
  );
}

export default App;
