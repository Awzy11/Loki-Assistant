import { useEffect, useState } from "react";
import { isTauri } from "@tauri-apps/api/core";
import {
  getClaudeConfig,
  getLlmConfig,
  getStoredApiToken,
  saveClaudeConfig,
  saveLlmConfig,
  setStoredApiToken,
  type ClaudeConfig,
  type PublicBackend,
} from "./transport";

type Vendor = "ollama" | "openai_compatible" | "anthropic";

const VENDOR_FIELDS: Record<Vendor, string[]> = {
  ollama: ["host", "port", "model"],
  openai_compatible: ["base_url", "model"],
  anthropic: ["model"],
};

const VENDOR_LABELS: Record<Vendor, string> = {
  ollama: "Ollama (local)",
  openai_compatible: "OpenAI-compatible",
  anthropic: "Anthropic",
};

function BackendForm({ section, label }: { section: "llm" | "embedding"; label: string }) {
  const [vendor, setVendor] = useState<Vendor>("ollama");
  const [fields, setFields] = useState<Record<string, string>>({});
  const [apiKey, setApiKey] = useState("");
  const [hasApiKey, setHasApiKey] = useState(false);
  const [status, setStatus] = useState<string | null>(null);
  const [loading, setLoading] = useState(true);

  useEffect(() => {
    getLlmConfig(section)
      .then((cfg: PublicBackend | null) => {
        if (cfg) {
          const v = (cfg.vendor as Vendor) || "ollama";
          setVendor(v);
          setHasApiKey(cfg.has_api_key);
          const f: Record<string, string> = {};
          for (const key of VENDOR_FIELDS[v] ?? []) {
            if (key in cfg) f[key] = String(cfg[key]);
          }
          setFields(f);
        }
      })
      .catch(() => {})
      .finally(() => setLoading(false));
  }, [section]);

  function updateField(key: string, value: string) {
    setFields((f) => ({ ...f, [key]: value }));
  }

  async function save() {
    setStatus(null);
    const payload: Record<string, unknown> = { vendor };
    for (const key of VENDOR_FIELDS[vendor]) {
      const raw = fields[key] ?? "";
      payload[key] = key === "port" ? Number(raw) : raw;
    }
    if (apiKey.trim()) payload.api_key = apiKey.trim();

    try {
      await saveLlmConfig(section, payload);
      setApiKey("");
      if (payload.api_key) setHasApiKey(true);
      setStatus("Saved — restart Loki for this to take effect.");
    } catch (e) {
      setStatus(`Error: ${String(e)}`);
    }
  }

  if (loading) return <div className="loki-settings-section">Loading {label}…</div>;

  return (
    <div className="loki-settings-section">
      <h2>{label}</h2>
      <label className="loki-settings-field">
        Vendor
        <select value={vendor} onChange={(e) => setVendor(e.currentTarget.value as Vendor)}>
          {(Object.keys(VENDOR_LABELS) as Vendor[]).map((v) => (
            <option key={v} value={v}>
              {VENDOR_LABELS[v]}
            </option>
          ))}
        </select>
      </label>
      {VENDOR_FIELDS[vendor].map((key) => (
        <label className="loki-settings-field" key={key}>
          {key}
          <input value={fields[key] ?? ""} onChange={(e) => updateField(key, e.currentTarget.value)} placeholder={key} />
        </label>
      ))}
      {vendor !== "ollama" && (
        <label className="loki-settings-field">
          API key {hasApiKey && <span className="loki-settings-hint">(already set — leave blank to keep it)</span>}
          <input
            type="password"
            value={apiKey}
            onChange={(e) => setApiKey(e.currentTarget.value)}
            placeholder={hasApiKey ? "••••••••" : "sk-..."}
          />
        </label>
      )}
      <button type="button" onClick={save}>
        Save {label}
      </button>
      {status && <div className="loki-settings-status">{status}</div>}
    </div>
  );
}

/**
 * Web-only — the standalone `loki-server` deployment guards `/api/config/*` and `/api/v1/*`
 * behind a bearer token (see `auth.rs`), and the browser has no way to read that token off
 * disk itself. Paste it once from `~/.config/loki/api_token` on the machine running
 * `loki-server`; stored in `localStorage`, never sent anywhere except as the Authorization
 * header on Loki's own API calls. The Tauri desktop app doesn't need this at all — its chat
 * and Routine Mode commands call `Core` directly over IPC, which is already the trust
 * boundary auth exists to establish for the HTTP surface (see `transport.ts`'s module doc).
 */
function ApiTokenSettings() {
  const [token, setToken] = useState(() => getStoredApiToken());
  const [status, setStatus] = useState<string | null>(null);

  function save() {
    setStoredApiToken(token);
    setStatus(token.trim() ? "Saved." : "Cleared.");
  }

  return (
    <div className="loki-settings-section">
      <h2>Loki API token</h2>
      <p className="loki-settings-note">
        Required for Routine Mode (running /bod, /eod, etc.) and for saving model config from
        this web deployment. Find it at <code>~/.config/loki/api_token</code> on the machine
        running <code>loki-server</code>.
      </p>
      <label className="loki-settings-field">
        Token
        <input
          type="password"
          value={token}
          onChange={(e) => setToken(e.currentTarget.value)}
          placeholder="paste token here"
        />
      </label>
      <button type="button" onClick={save}>
        Save token
      </button>
      {status && <div className="loki-settings-status">{status}</div>}
    </div>
  );
}

/**
 * `[claude]` — the CLI subprocess Routine Mode relays to. Not vendor/api_key-shaped like
 * `[llm]`/`[embedding]` (see `BackendForm` above), so it's a separate small form rather than
 * another `BackendForm` instance. Not selectable as a chat/embedding backend — this is
 * Routine Mode's own subprocess config, unrelated to which model answers ordinary chat.
 */
function ClaudeConfigForm() {
  const [config, setConfig] = useState<ClaudeConfig>({ binary_path: "claude", timeout_secs: 120, routine_working_dir: "" });
  const [status, setStatus] = useState<string | null>(null);
  const [loading, setLoading] = useState(true);

  useEffect(() => {
    getClaudeConfig()
      .then((cfg) => setConfig({ ...cfg, routine_working_dir: cfg.routine_working_dir ?? "" }))
      .catch(() => {})
      .finally(() => setLoading(false));
  }, []);

  async function save() {
    setStatus(null);
    try {
      await saveClaudeConfig({
        ...config,
        timeout_secs: Number(config.timeout_secs) || 120,
        routine_working_dir: config.routine_working_dir?.trim() ? config.routine_working_dir.trim() : null,
      });
      setStatus("Saved — restart Loki for this to take effect.");
    } catch (e) {
      setStatus(`Error: ${String(e)}`);
    }
  }

  if (loading) return <div className="loki-settings-section">Loading Claude subprocess…</div>;

  return (
    <div className="loki-settings-section">
      <h2>Claude subprocess (Routine Mode)</h2>
      <label className="loki-settings-field">
        Binary path
        <input
          value={config.binary_path}
          onChange={(e) => setConfig((c) => ({ ...c, binary_path: e.currentTarget.value }))}
          placeholder="claude"
        />
      </label>
      <label className="loki-settings-field">
        Routine working directory
        <input
          value={config.routine_working_dir ?? ""}
          onChange={(e) => setConfig((c) => ({ ...c, routine_working_dir: e.currentTarget.value }))}
          placeholder="/home/user/Desktop"
        />
      </label>
      <label className="loki-settings-field">
        Timeout (seconds)
        <input
          type="number"
          value={config.timeout_secs}
          onChange={(e) => setConfig((c) => ({ ...c, timeout_secs: Number(e.currentTarget.value) }))}
        />
      </label>
      <button type="button" onClick={save}>
        Save Claude subprocess config
      </button>
      {status && <div className="loki-settings-status">{status}</div>}
    </div>
  );
}

export default function Settings() {
  return (
    <div className="loki-settings">
      <p className="loki-settings-note">
        Changes take effect on Loki's next restart — no hot-swap yet. "Claude subprocess" below
        is Routine Mode's own subprocess config (the owner's personal Claude Code subscription) —
        it's not selectable as a chat/embedding backend, that stays BYOK via the sections below.
      </p>
      {!isTauri() && <ApiTokenSettings />}
      <BackendForm section="llm" label="Chat model" />
      <BackendForm section="embedding" label="Embedding model" />
      <ClaudeConfigForm />
    </div>
  );
}
