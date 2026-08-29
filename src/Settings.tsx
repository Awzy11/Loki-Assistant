import { useEffect, useState } from "react";
import { getLlmConfig, saveLlmConfig, type PublicBackend } from "./transport";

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

export default function Settings() {
  return (
    <div className="loki-settings">
      <p className="loki-settings-note">
        Changes take effect on Loki's next restart — no hot-swap yet. The "escalate to Claude"
        feature (the owner's personal Claude Code subscription) is a separate, non-BYOK feature and
        isn't configured here — it's not selectable as a chat/embedding backend by design.
      </p>
      <BackendForm section="llm" label="Chat model" />
      <BackendForm section="embedding" label="Embedding model" />
    </div>
  );
}
