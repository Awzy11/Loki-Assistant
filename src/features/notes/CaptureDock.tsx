import { useEffect, useRef, useState } from "react";
import NotesPage, { hasDraft } from "./NotesPage";
import { addCapture, getCaptures, type Captures } from "../../transport";
import { useDraggable } from "../../useDraggable";

const OPEN_KEY = "loki-notes-open";
const TEXT_KEY = "loki-capture-draft";
const POS_KEY = "loki-dock-pos";

function read(key: string) {
  try {
    return localStorage.getItem(key) ?? "";
  } catch {
    return "";
  }
}
function write(key: string, value: string) {
  try {
    localStorage.setItem(key, value);
  } catch {
    /* private window */
  }
}

/** Quick capture into today's note, floating on every tab. Drag the button (or the panel's header) out of the way; Ctrl+Alt+N
 *  toggles it. The longer notes pad is the second tab. */
export default function CaptureDock() {
  const [open, setOpen] = useState(() => read(OPEN_KEY) === "1");
  const [tab, setTab] = useState<"capture" | "notes">("capture");
  const [text, setText] = useState(() => read(TEXT_KEY));
  const [data, setData] = useState<Captures | null>(null);
  const [busy, setBusy] = useState(false);
  const [status, setStatus] = useState<string | null>(null);
  const [padDraft, setPadDraft] = useState(hasDraft);
  const box = useRef<HTMLTextAreaElement>(null);
  const drag = useDraggable(POS_KEY, open);

  useEffect(() => write(OPEN_KEY, open ? "1" : "0"), [open]);
  useEffect(() => write(TEXT_KEY, text), [text]);
  useEffect(() => {
    const k = (e: KeyboardEvent) => {
      if (e.ctrlKey && e.altKey && e.key.toLowerCase() === "n") {
        e.preventDefault();
        setOpen((o) => !o);
      }
    };
    window.addEventListener("keydown", k);
    return () => window.removeEventListener("keydown", k);
  }, []);
  useEffect(() => {
    if (!open || tab !== "capture") return;
    box.current?.focus();
    getCaptures().then(setData).catch(() => {});
  }, [open, tab]);

  async function save() {
    const sent = text;
    if (!sent.trim() || busy) return;
    setBusy(true);
    setStatus(null);
    try {
      const r = await addCapture(sent);
      setData(r);
      setStatus(r.message ?? "Captured.");
      // keep anything typed while it was saving
      setText((now) => (now === sent ? "" : now));
    } catch (e) {
      setStatus(`Not saved, your text is still here. ${e instanceof Error ? e.message : String(e)}`);
    } finally {
      setBusy(false);
      box.current?.focus();
    }
  }

  const waiting = !!text.trim() || padDraft;
  return (
    <div className={`nd ${open ? "open" : ""}`} ref={drag.ref} style={drag.style}>
      {/* stays mounted when collapsed so the drafts survive tab changes */}
      <div className="nd-panel" hidden={!open}>
        <header {...drag.handle} title="Drag to move">
          <div className="nd-tabs" role="tablist">
            <button type="button" role="tab" aria-selected={tab === "capture"} className={`loki-chipbtn ${tab === "capture" ? "on" : ""}`} onClick={() => setTab("capture")}>Capture</button>
            <button type="button" role="tab" aria-selected={tab === "notes"} className={`loki-chipbtn ${tab === "notes" ? "on" : ""}`} onClick={() => setTab("notes")}>Notes pad{padDraft && <i className="nd-dot" />}</button>
          </div>
          <span className="nd-actions">
            {drag.moved && <button type="button" className="loki-chipbtn" onClick={drag.reset}>Reset position</button>}
            <button type="button" className="loki-chipbtn" onClick={() => setOpen(false)} aria-label="Collapse">Collapse ▾</button>
          </span>
        </header>
        <div className="nd-body" hidden={tab !== "capture"}>
          <textarea
            ref={box}
            className="nd-capture"
            rows={3}
            value={text}
            placeholder="Capture a thought for today…"
            aria-label="New capture"
            onChange={(e) => setText(e.target.value)}
            onKeyDown={(e) => {
              // on touch keyboards Enter makes a new line and the button saves
              if (e.key === "Enter" && !e.shiftKey && !e.nativeEvent.isComposing && !window.matchMedia("(pointer: coarse)").matches) {
                e.preventDefault();
                void save();
              }
            }}
          />
          <div className="nd-save">
            <button type="button" className="loki-chipbtn on" disabled={busy || !text.trim()} onClick={() => void save()}>{busy ? "Saving…" : "Capture"}</button>
            {status && <small role="status">{status}</small>}
          </div>
          {data && data.items.length > 0 && (
            <ul className="nd-list" aria-label="Today's captures">
              {[...data.items].reverse().map((c, i) => <li key={`${data.items.length - i}`}>{c}</li>)}
            </ul>
          )}
        </div>
        <div className="nd-body" hidden={tab !== "notes"}><NotesPage onDraft={setPadDraft} /></div>
      </div>
      {!open && (
        <button type="button" className="nd-tab" {...drag.handle} onClick={() => { if (!drag.wasDragged()) setOpen(true); }} aria-label="Open capture" title="Capture (drag to move)">
          ✎<span className="nd-tab-label"> Capture</span>{waiting && <i className="nd-dot" title="Unsaved text" />}
        </button>
      )}
    </div>
  );
}
