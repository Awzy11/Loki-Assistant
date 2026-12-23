import { memo, useState } from "react";
import ReactMarkdown from "react-markdown";
import remarkGfm from "remark-gfm";
import type { Components } from "react-markdown";
import { isValidElement, type ReactElement } from "react";
import { UiBlock, UI_LANG } from "./GenUI";
import { canAlwaysAllow, grantHost, type Block, type PermissionBlock, type ToolBlock } from "./transport";

/** One-line description of a tool call's arguments for the collapsed card header: the first
 * string-valued argument that looks like what the tool is acting on. */
function summarizeInput(input: unknown): string {
  if (!input || typeof input !== "object") return "";
  const obj = input as Record<string, unknown>;
  // Remote commands: the host matters as much as the command.
  if (typeof obj.host === "string" && typeof obj.command === "string") {
    return `${obj.host} $ ${obj.command}`.replace(/\s+/g, " ").slice(0, 160);
  }
  const preferred = ["file_path", "path", "filepath", "command", "query", "pattern", "url", "title", "content"];
  for (const key of preferred) {
    if (typeof obj[key] === "string") return String(obj[key]).replace(/\s+/g, " ").slice(0, 120);
  }
  const first = Object.values(obj).find((v) => typeof v === "string");
  return typeof first === "string" ? first.replace(/\s+/g, " ").slice(0, 120) : "";
}

/** Claude Code names MCP tools `mcp__server__tool`; show `server · tool`. */
function prettyToolName(name: string): string {
  const m = /^mcp__(.+?)__(.+)$/.exec(name);
  return m ? `${m[1]} · ${m[2]}` : name;
}

const RESULT_PREVIEW_CHARS = 4000;

export function ToolCard({ tool }: { tool: ToolBlock }) {
  const [open, setOpen] = useState(false);
  const running = tool.result === undefined;
  const state = running ? "running" : tool.isError ? "error" : "ok";
  const summary = summarizeInput(tool.input);
  const result = tool.result ?? "";
  return (
    <div className={`loki-tool loki-tool-${state}`}>
      <button type="button" className="loki-tool-head" onClick={() => setOpen((o) => !o)} aria-expanded={open}>
        <span className="loki-tool-status" aria-label={state}>
          {running ? <span className="loki-spinner" /> : tool.isError ? "✗" : "✓"}
        </span>
        <span className="loki-tool-name">{prettyToolName(tool.name)}</span>
        {summary && <span className="loki-tool-summary">{summary}</span>}
        <span className="loki-tool-chevron">{open ? "▾" : "▸"}</span>
      </button>
      {open && (
        <div className="loki-tool-body">
          <div className="loki-tool-label">Input</div>
          <pre>{JSON.stringify(tool.input, null, 2)}</pre>
          {!running && (
            <>
              <div className="loki-tool-label">{tool.isError ? "Error" : "Result"}</div>
              <pre>
                {result.slice(0, RESULT_PREVIEW_CHARS)}
                {result.length > RESULT_PREVIEW_CHARS ? `\n… ${result.length - RESULT_PREVIEW_CHARS} more characters` : ""}
              </pre>
            </>
          )}
        </div>
      )}
    </div>
  );
}

/** Mirrors `bridge::is_draft_tool`: tools that send a message to someone get a draft card instead of Yes / No. */
export function isDraftTool(tool: string): boolean {
  const n = (tool.split("__").pop() ?? tool).toLowerCase();
  return ["send_message", "send_to_channel", "send_email", "send_mail", "reply", "forward", "send_text", "send_sms"].some((k) => n.includes(k));
}

/** Long fields get a text box; short ones (to, subject, channel) a single line. */
const LONG_FIELDS = /^(body|text|message|content|html|markdown|reply|note)$/i;

/** A message Loki wants to send, shown as a draft: edit any text field, then Send (the approval) or Don't send.
 *  Only the fields already in the draft can change; the server ignores anything else. */
export function DraftCard({ block, onAnswer }: { block: PermissionBlock; onAnswer?: AnswerFn }) {
  const input = (block.input && typeof block.input === "object" ? block.input : {}) as Record<string, unknown>;
  const fields = Object.entries(input).filter(([, v]) => typeof v === "string") as [string, string][];
  const [edits, setEdits] = useState<Record<string, string>>(() => Object.fromEntries(fields));
  const pending = block.status === "pending" && !!onAnswer;
  const changed = fields.filter(([k, v]) => edits[k] !== v);
  return (
    <div className={`loki-perm loki-draft loki-perm-${block.status}`}>
      <div className="loki-perm-head">
        <span className="loki-perm-icon">✎</span>
        <span className="loki-tool-name">Draft · {prettyToolName(block.tool)}</span>
        <span className="loki-perm-state">
          {block.status === "pending" ? "check it, edit it, then send" : block.status === "allowed" ? "sent" : block.status === "resolved" ? "answered on another device" : "not sent"}
        </span>
      </div>
      <div className="loki-draft-fields">
        {fields.map(([k]) => (
          <label key={k} className="loki-draft-field">
            <span className="loki-draft-label">{k.replace(/_/g, " ")}</span>
            {LONG_FIELDS.test(k) ? (
              <textarea rows={Math.min(12, Math.max(3, (edits[k] ?? "").split("\n").length + 1))} value={edits[k] ?? ""} disabled={!pending} onChange={(e) => setEdits({ ...edits, [k]: e.target.value })} />
            ) : (
              <input type="text" value={edits[k] ?? ""} disabled={!pending} onChange={(e) => setEdits({ ...edits, [k]: e.target.value })} />
            )}
          </label>
        ))}
      </div>
      {pending && (
        <div className="loki-perm-actions">
          <button type="button" className="loki-perm-yes" onClick={() => onAnswer!(block.id, true, false, Object.fromEntries(changed.map(([k]) => [k, edits[k]])))}>
            {changed.length ? "Send with my edits" : "Send"}
          </button>
          <button type="button" className="loki-perm-no" onClick={() => onAnswer!(block.id, false, false)}>
            Don't send
          </button>
        </div>
      )}
    </div>
  );
}

/** An answer to an approval; `edits` carries a draft card's changed fields. */
export type AnswerFn = (id: string, allow: boolean, always: boolean, edits?: Record<string, string>) => void;

export function PermissionCard({
  block,
  onAnswer,
}: {
  block: PermissionBlock;
  onAnswer?: AnswerFn;
}) {
  if (isDraftTool(block.tool)) return <DraftCard block={block} onAnswer={onAnswer} />;
  return <ApprovalCard block={block} onAnswer={onAnswer} />;
}

function ApprovalCard({
  block,
  onAnswer,
}: {
  block: PermissionBlock;
  onAnswer?: AnswerFn;
}) {
  const summary = summarizeInput(block.input);
  return (
    <div className={`loki-perm loki-perm-${block.status}`}>
      <div className="loki-perm-head">
        <span className="loki-perm-icon">{block.status === "pending" ? "⚠" : block.status === "allowed" ? "✓" : block.status === "resolved" ? "↪" : "✗"}</span>
        <span className="loki-tool-name">{prettyToolName(block.tool)}</span>
        <span className="loki-perm-state">
          {block.status === "pending"
            ? "needs your approval"
            : block.status === "allowed"
              ? block.auto
                ? "allowed (always rule)"
                : "allowed"
              : block.status === "resolved"
                ? "answered on another device"
                : "denied"}
        </span>
      </div>
      {summary && <div className="loki-tool-summary loki-perm-summary">{summary}</div>}
      <details className="loki-perm-details">
        <summary>details</summary>
        <pre>{JSON.stringify(block.input, null, 2)}</pre>
      </details>
      {block.status === "pending" && onAnswer && (
        <div className="loki-perm-actions">
          <button type="button" className="loki-perm-yes" onClick={() => onAnswer(block.id, true, false)}>
            Yes
          </button>
          {block.tool.endsWith("remote_run_command") && typeof (block.input as { host?: unknown })?.host === "string" && (
            <button
              type="button"
              title="Stop asking for non-destructive commands on this host for 2 hours"
              onClick={() => grantHost((block.input as { host: string }).host, 120).then(() => onAnswer(block.id, true, false)).catch(() => onAnswer(block.id, true, false))}
            >
              Yes, trust host 2h
            </button>
          )}
          {canAlwaysAllow(block.tool, block.input) && (
            <button type="button" onClick={() => onAnswer(block.id, true, true)} title="Stop asking for this kind of action">
              Yes, always
            </button>
          )}
          <button type="button" className="loki-perm-no" onClick={() => onAnswer(block.id, false, false)}>
            No
          </button>
        </div>
      )}
    </div>
  );
}

/** Loading a remote image tells its server whatever is in the address, so a reply could carry data out just by being shown.
 * Only images from Loki itself or embedded in the text are displayed; others are named, with the full address visible. */
function SafeImage({ src, alt }: { src?: string | Blob; alt?: string }) {
  const url = typeof src === "string" ? src : "";
  const local = /^data:image\//i.test(url) || (url.startsWith("/") && !url.startsWith("//") && !url.startsWith("/\\"));
  if (local && url.startsWith("/api/v1/files/")) return <a className="chat-img" href={url} target="_blank" rel="noreferrer" title={alt ?? "Open full size"}><img src={url} alt={alt ?? ""} loading="lazy" /></a>;
  if (local) return <img src={url} alt={alt ?? ""} />;
  return <span className="loki-blocked-image">[image not loaded{alt ? `: ${alt}` : ""}] {url}</span>;
}

const FILE_KIND: [RegExp, string][] = [[/\.pdf$/i, "PDF"], [/\.(csv|xlsx?)$/i, "TABLE"], [/\.(md|txt|docx?)$/i, "DOC"], [/\.(html?|json|svg)$/i, "CODE"], [/\.(mp3|wav|m4a)$/i, "AUDIO"], [/\.(mp4|mov|webm)$/i, "VIDEO"], [/\.(pptx?)$/i, "SLIDES"], [/\.zip$/i, "ZIP"]];

/** Links to files Loki shared (`/api/v1/files/…`) become cards: PDFs, audio and video preview in place, the rest
 *  open or download. Every other link is a normal link. */
function ChatLink({ href, children }: { href?: string; children?: React.ReactNode }) {
  const url = href ?? "";
  if (!url.startsWith("/api/v1/files/")) return <a href={url}>{children}</a>;
  const name = decodeURIComponent(url.split("?")[0].split("/").pop() ?? "file");
  const kind = FILE_KIND.find(([re]) => re.test(name))?.[1] ?? "FILE";
  return (
    <span className="chat-file">
      <span className="chat-file-row">
        <span className="chat-file-kind">{kind}</span>
        <span className="chat-file-name">{name}</span>
        <a className="chat-file-btn" href={url} target="_blank" rel="noreferrer">Open</a>
        <a className="chat-file-btn" href={url} download={name}>Download</a>
      </span>
      {kind === "PDF" && <iframe className="chat-file-pdf" src={url} title={name} />}
      {kind === "AUDIO" && <audio className="chat-file-media" src={url} controls preload="none" />}
      {kind === "VIDEO" && <video className="chat-file-media" src={url} controls preload="metadata" />}
    </span>
  );
}

/** Fenced ```loki-ui blocks become generative-UI views; every other code block is unchanged. */
const MD_COMPONENTS: Components = {
  img: SafeImage,
  a: ChatLink,
  pre({ children, node: _node, ...rest }) {
    const child = Array.isArray(children) ? children[0] : children;
    if (isValidElement(child)) {
      const props = (child as ReactElement<{ className?: string; children?: unknown }>).props;
      if (props.className?.split(/\s+/).includes(`language-${UI_LANG}`)) {
        return <UiBlock raw={String(props.children ?? "")} />;
      }
    }
    return <pre {...rest}>{children}</pre>;
  },
};

function MarkdownView({ text }: { text: string }) {
  return (
    <div className="loki-turn-content">
      <ReactMarkdown remarkPlugins={[remarkGfm]} components={MD_COMPONENTS}>{text}</ReactMarkdown>
    </div>
  );
}

/** Memoized: the chat box's text lives at the top of the app, so without this every keystroke re-parsed the
 *  markdown of every message on screen (the typing lag, 2026-12-10). */
export const Markdown = memo(MarkdownView);

export function BlockList({
  blocks,
  onAnswer,
}: {
  blocks: Block[];
  onAnswer?: AnswerFn;
}) {
  return (
    <>
      {blocks.map((b, i) =>
        b.kind === "text" ? (
          <Markdown key={i} text={b.text} />
        ) : b.kind === "permission" ? (
          <PermissionCard key={b.id} block={b} onAnswer={onAnswer} />
        ) : (
          <ToolCard key={b.id || i} tool={b} />
        ),
      )}
    </>
  );
}
