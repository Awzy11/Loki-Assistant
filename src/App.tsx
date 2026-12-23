import Rail, { SpaceTabs } from "./Rail";
import StartPage from "./StartPage";
import SideMenu, { BottomTabs, SpacesList } from "./layoutA/SideMenu";
import TasksPanel, { ThreadCard, type LiveRun } from "./layoutA/TasksPanel";
import MainPanel, { useMainOverview } from "./layoutA/MainPanel";
import { RightPanel, ThreadsList, openSpaceChat, useChatThreads, type PanelTab } from "./layoutA/ThreadsPanel";
import { pageContext, stripPageContext } from "./layoutA/pageContext";
import { SpaceHeader, SpacePanel, spaceTabKey, type SpaceTab } from "./layoutA/SpacePage";
import { markScopeStarted, scopeSession, scopeStarted, setScopeSession, spaceByKey, useLayoutChoice, type SpaceA } from "./layoutA/spaces";
import FitnessPage from "./features/fitness/FitnessPage";
import LibraryPage from "./features/library/LibraryPage";
import { useEffect, useRef, useState } from "react";
import { BlockList, Markdown, isDraftTool } from "./Blocks";
import { UiSendContext } from "./GenPlan";
import VoiceMode from "./features/voice/VoiceMode";
import {
  streamMessage,
  getHistory,
  captureScreenshot,
  canCaptureScreen,
  getStoredApiToken,
  getCurrentSessionId,
  getScreenClearMarker,
  setScreenClearMarker,
  newSession,
  listSessions,
  setMainChat,
  getSpaceChat,
  cancelTurn,
  renameSession,
  listEngines,
  setEngine,
  switchSession,
  respondBridge,
  watchSession,
  getClientId,
  runDeviceTool,
  addPermissionRule,
  formatStamp,
  listCommands,
  type SlashCommand,
  nowStamp,
  type Block,
  type EngineList,
  type SessionSummary,
  type StreamEvent,
  type Turn,
  type UsageInfo,
  type ContextReport,
  getContext,
} from "./transport";
import Settings from "./Settings";
import Lessons from "./Lessons";
import Mic from "./Mic";
import ContextPanel, { ContextChip } from "./ContextPanel";
import Reports from "./Reports";
import NeedsYouPage from "./NeedsYou";
import HomePage from "./HomePage";
import { MAX_PHOTOS, photoData, shrinkPhoto } from "./photos";
import NeedsPage from "./NeedsPage";
import BriefingPage from "./BriefingPage";
import MailReviewPage from "./features/mail/MailReviewPage";
import MailDashboard from "./features/mail/MailDashboard";
import CaptureDock from "./features/notes/CaptureDock";
import MeetingPage, { MeetingPill } from "./features/meeting_vault/MeetingPage";
import { IconAuto, IconCamera, IconCloud, IconPhoto, IconLock, IconQueue, IconSend, IconStop, IconVoice } from "./ComposerIcons";
import NewsDashboard from "./NewsDashboard";
import BreachWatch from "./features/breach/BreachWatch";
import LeadsDashboard from "./LeadsDashboard";
import { RunContext, RoutinesPage } from "./features/routines/routines";
import Form from "./features/routines/forms";
import { RefreshContext } from "./refresh";
import DayPage from "./DayPage";
import ChatLanding from "./ChatLanding";
import Toast, { type ToastData } from "./Toast";
import { desktopAsk, desktopNotify, getAlertPrefs, playChime } from "./alerts";
import { useNudges } from "./useNudges";
import TopNav from "./TopNav";
import { navigate, parseRoute, usePath } from "./router";
import { useNeeds } from "./useNeeds";
import Troubleshoot from "./Troubleshoot";
import TurnActions from "./TurnActions";
import Login from "./Login";
import "./App.css";
import "./cyber.css";
import "./layoutA/layoutA.css";

/** Per-provider badge shown on assistant turns that carry `via` (see `Turn`'s doc comment —
 * only turns added this page session have it). `cloud: true` picks the amber cloud styling,
 * `cloud: false` the green local styling, matching the session-level banner's color scheme.
 * An unrecognized `via` value (a future BYOK vendor added to the backend before this map is
 * updated) still renders — generic cloud icon, capitalized name — rather than disappearing. */
const VIA_BADGES: Record<string, { label: string; icon: string; cloud: boolean }> = {
  claude: { label: "Claude Code", icon: "☁️", cloud: true },
  "claude-inference": { label: "Claude (Loki's loop)", icon: "☁️", cloud: true },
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

/** "5h 43%" chip from the Claude CLI's rate-limit info; amber past 70%, red past 90%. */
function usageChip(usage: UsageInfo | null) {
  const w = usage?.unifiedWindows?.five_hour;
  if (!w || typeof w.utilization !== "number") return null;
  const pct = Math.round(w.utilization * 100);
  const level = pct >= 90 ? "high" : pct >= 70 ? "mid" : "low";
  const resets = w.resetsAt ? ` — resets ${new Date(w.resetsAt * 1000).toLocaleTimeString([], { hour: "numeric", minute: "2-digit" })}` : "";
  return (
    <span className={`loki-usage loki-usage-${level}`} title={`Claude 5-hour usage window${resets}`}>
      {" "}
      · Claude 5h {pct}%
    </span>
  );
}

/** Same breakpoint as the CSS where the conversations sidebar becomes an overlay drawer. */
class DroppedStream extends Error {
  constructor() {
    super("The connection closed before Loki finished replying.");
  }
}

function isTouchDevice(): boolean {
  return typeof window !== "undefined" && window.matchMedia("(pointer: coarse)").matches;
}

function isNarrowScreen(): boolean {
  return typeof window !== "undefined" && window.matchMedia("(max-width: 700px)").matches;
}

function App() {
  const [loggedIn, setLoggedIn] = useState(() => !!getStoredApiToken());
  // Real URLs: / is Home, /needs, /b/<card>, /chat, /reports, /lessons, /settings (see router.ts).
  const path = usePath();
  const route = parseRoute(path);
  const [layout] = useState(useLayoutChoice);
  const layoutA = layout === "a";
  const needs = useNeeds(loggedIn);
  useNudges(loggedIn);
  const sessionsRef = useRef<SessionSummary[]>([]);
  // Messages typed while a reply is still running wait here and go out, in order, when it finishes.
  const [queue, setQueue] = useState<{ id: number; sid: string; text: string }[]>([]);
  const [queuePaused, setQueuePaused] = useState(false);
  const [toast, setToast] = useState<ToastData | null>(null);
  const routeRef = useRef(route);
  routeRef.current = route;
  const queueSid = getCurrentSessionId() ?? "";
  useEffect(() => {
    const names: Record<string, string> = { home: "Home", needs: "Needs you", needslist: "Needs you", chat: "Chat", improve: "Improve", maildash: "Mail", newsdash: "News", leadsdash: "Leads", meeting: "Meeting", mailreview: "Inbox review", reports: "Reports", lessons: "Lessons", settings: "Settings", brief: "Briefing", day: "Day", routine: "Routine", breach: "Breach Watch" };
    document.title = route.name === "home" ? "Loki" : `Loki — ${names[route.name] ?? ""}`;
  }, [route.name]);
  const [showTroubleshoot, setShowTroubleshoot] = useState(false);
  const [commands, setCommands] = useState<SlashCommand[]>([]);
  const [slashIndex, setSlashIndex] = useState(0);
  const [slashDismissed, setSlashDismissed] = useState(false);
  const [history, setHistory] = useState<Turn[]>([]);
  // Turns before this index are hidden from view, not deleted — see transport.ts's
  // `getScreenClearMarker`/`setScreenClearMarker` doc comment. Purely a "don't overwhelm me
  // with a wall of scrollback" control, distinct from clearing the actual conversation.
  const [clearedCount, setClearedCount] = useState(0);
  const [input, setInput] = useState("");
  const [sending, setSending] = useState(false);
  const [elapsedSec, setElapsedSec] = useState(0);
  // The turn being streamed right now. `null` when idle.
  const [live, setLive] = useState<Block[] | null>(null);
  const [voiceOpen, setVoiceOpen] = useState(false);
  const [liveStatus, setLiveStatus] = useState<string | null>(null);
  const [usage, setUsage] = useState<UsageInfo | null>(null);
  const [ctxReport, setCtxReport] = useState<ContextReport | null>(null);
  const [showCtx, setShowCtx] = useState(false);
  const [sessions, setSessions] = useState<SessionSummary[]>([]);
  useEffect(() => {
    sessionsRef.current = sessions;
  }, [sessions]);
  const [engineList, setEngineList] = useState<EngineList | null>(null);
  // Ask page (UI rule: the transcript and the box are the page): model, usage and context live behind one button.
  const [showOpts, setShowOpts] = useState(() => localStorage.getItem("loki-chat-options") === "1");
  const toggleOpts = () => setShowOpts((v) => { localStorage.setItem("loki-chat-options", v ? "0" : "1"); return !v; });
  const [currentId, setCurrentId] = useState<string | null>(getCurrentSessionId());
  // Refreshed when the conversation changes and after every turn (sending flips back to false).
  useEffect(() => {
    if (!loggedIn || !currentId || sending) return;
    getContext(currentId).then(setCtxReport).catch(() => {});
  }, [loggedIn, currentId, sending, history.length]);
  const [sidebarOpen, setSidebarOpen] = useState(() => {
    // On a phone the sidebar is an overlay drawer: never start with it covering the chat.
    if (isNarrowScreen()) return false;
    try {
      const saved = localStorage.getItem("loki_sidebar_open");
      if (saved !== null) return saved === "1";
    } catch {
      // fall through to the width-based default
    }
    return window.innerWidth >= 900;
  });
  // A turn another client (phone, sidebar, another window) is running on this conversation.
  const [remoteBusy, setRemoteBusy] = useState(false);
  const abortRef = useRef<AbortController | null>(null);
  const recoverTimer = useRef<number | undefined>(undefined);
  // Mirror of the live blocks for handlers that run outside the render that created them
  // (stream callbacks, approval-button clicks).
  const liveRef = useRef<Block[]>([]);
  function setLiveBlocks(next: Block[]) {
    liveRef.current = next;
    setLive(next);
  }
  const [error, setError] = useState<string | null>(null);
  const [inRoutineMode, setInRoutineMode] = useState(false);
  const [forceLocal, setForceLocal] = useState(false);
  // #13 — a captured screenshot staged for the next outgoing message, or null if none.
  // "Staged, not sent yet" (rather than capturing-and-sending in one step) so you can see
  // what's about to go out and back out before it's actually attached to a turn.
  const [pendingScreenshot, setPendingScreenshot] = useState<string | null>(null);
  const [photos, setPhotos] = useState<string[]>([]); // data: URLs, shrunk, waiting for the next message
  const photoInputRef = useRef<HTMLInputElement>(null);
  const addPhotos = async (files: Iterable<Blob>) => {
    const list = Array.from(files).filter((f) => f.type.startsWith("image/"));
    if (!list.length) return;
    try {
      const shrunk = await Promise.all(list.map((f) => shrinkPhoto(f)));
      setPhotos((cur) => {
        if (cur.length + shrunk.length > MAX_PHOTOS) setError(`Up to ${MAX_PHOTOS} photos per message.`);
        return [...cur, ...shrunk].slice(0, MAX_PHOTOS);
      });
    } catch {
      setError("Couldn't read that photo. Try a JPEG or PNG.");
    }
  };
  const [capturing, setCapturing] = useState(false);
  const [screenCaptureAvailable, setScreenCaptureAvailable] = useState(false);
  const bottomRef = useRef<HTMLDivElement>(null);
  const textareaRef = useRef<HTMLTextAreaElement>(null);

  function reloadHistory() {
    return getHistory()
      .then(({ turns, inRoutineMode: restored, forceLocal: restoredForceLocal, busy }) => {
        // A turn that outlived our connection is still running server-side: show it as busy;
        // the mirror below reattaches and `done` reloads the finished reply.
        // An approval replayed by the mirror may land before this reply: it still waits on us, so keep it showing.
        const waiting = liveRef.current.some((b) => b.kind === "permission" && b.status === "pending");
        if (abortRef.current === null) setRemoteBusy(busy || waiting);
        setHistory(turns.map((t) => (t.role === "user" ? { ...t, content: stripPageContext(t.content) } : t)));
        // Clamp to `turns.length` in case the marker is stale (e.g. left over from a
        // session that got reset) — never hide a turn count larger than what actually exists.
        setClearedCount(Math.min(getScreenClearMarker(getCurrentSessionId()), turns.length));
        setInRoutineMode(restored);
        setForceLocal(restoredForceLocal);
      })
      .catch(() => {});
  }

  function refreshEngines() {
    listEngines().then(setEngineList).catch(() => {});
  }

  function chooseEngine(engine: string, scope: "session" | "default") {
    setEngine(engine, scope)
      .then(() => {
        setCurrentId(getCurrentSessionId());
        refreshEngines();
      })
      .catch((e) => setError(String(e)));
  }

  function promptRename(sess: SessionSummary) {
    const next = window.prompt("Rename conversation", sess.title);
    if (next === null || !next.trim() || next.trim() === sess.title) return;
    renameSession(sess.session_id, next)
      .then(refreshSessions)
      .catch((e) => window.alert(`Couldn't rename: ${e instanceof Error ? e.message : e}`));
  }

  function refreshSessions() {
    listSessions().then(setSessions).catch(() => {});
  }

  useEffect(() => {
    reloadHistory();
    refreshSessions();
    refreshEngines();
    listCommands().then(setCommands).catch(() => {});
    // A tapped notification opens /?session=<id>: jump straight to that conversation.
    try {
      const target = new URLSearchParams(window.location.search).get("session");
      if (target) navigate(`/chat/${encodeURIComponent(target)}`, { replace: true });
    } catch {
      // not a browser context
    }
    canCaptureScreen().then(setScreenCaptureAvailable);
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, []);

  function toggleSidebar() {
    setSidebarOpen((open) => {
      try {
        localStorage.setItem("loki_sidebar_open", open ? "0" : "1");
      } catch {
        // Best-effort persistence.
      }
      return !open;
    });
  }

  // Ctrl+B (Cmd+B on a Mac) shows or hides the conversation list while in chat.
  useEffect(() => {
    const onKey = (e: KeyboardEvent) => {
      if ((e.ctrlKey || e.metaKey) && !e.shiftKey && !e.altKey && e.key.toLowerCase() === "b" && route.name === "chat") {
        e.preventDefault();
        toggleSidebar();
      }
    };
    window.addEventListener("keydown", onKey);
    return () => window.removeEventListener("keydown", onKey);
  }, [route.name]); // eslint-disable-line react-hooks/exhaustive-deps

  /** On a phone the drawer should get out of the way once you've chosen (not persisted). */
  function closeDrawerIfNarrow() {
    if (isNarrowScreen()) setSidebarOpen(false);
  }

  function openSession(id: string) {
    if (sending) return;
    closeDrawerIfNarrow();
    if (id === currentId && route.name === "chat" && route.id === id) return;
    navigate(`/chat/${encodeURIComponent(id)}`);
  }

  // The URL decides which conversation is on screen: /chat is a fresh landing page, /chat/<id> an existing one.
  const chatId = route.name === "chat" ? route.id ?? "" : null;
  useEffect(() => {
    if (chatId === null || !loggedIn) return;
    if (chatId) {
      if (chatId !== getCurrentSessionId()) {
        switchSession(chatId);
        setCurrentId(chatId);
        setError(null);
        setHistory([]);
        reloadHistory();
        refreshEngines();
      }
    } else if (!sending && (history.length > 0 || clearedCount > 0)) {
      clearConversation();
    }
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, [chatId, loggedIn]);
  // The first message from the landing page turns it into a real conversation URL.
  useEffect(() => {
    if (sending && chatId === "" && currentId) navigate(`/chat/${encodeURIComponent(currentId)}`, { replace: true });
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, [sending]);
  // The server names a conversation with the local model a few seconds after a turn ends; pick the title up.
  useEffect(() => {
    if (sending) return;
    const t1 = window.setTimeout(refreshSessions, 6000);
    const t2 = window.setTimeout(refreshSessions, 20000);
    return () => {
      window.clearTimeout(t1);
      window.clearTimeout(t2);
    };
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, [sending]);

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
    setCurrentId(newSession());
    refreshEngines();
    setHistory([]);
    setClearedCount(0);
    setError(null);
    setInRoutineMode(false);
    setForceLocal(false);
  }

  // "Ask Loki" from a card: a new conversation with the prompt filled in (never auto-sent).
  // Where the next new chat was opened from, for the server's main-chat link (read once, on its first message).
  const originRef = useRef<string | undefined>(undefined);
  function askLoki(prompt: string) {
    clearConversation();
    originRef.current = "home";
    setInput(prompt);
    navigate("/chat");
  }

  // A routine button: a fresh chat with the command sent for you (or queued, if a reply is still running).
  const [pendingRun, setPendingRun] = useState<string | null>(null);
  function runLoki(command: string) {
    if (sending || remoteBusy) {
      navigate("/chat");
      void send(command);
      return;
    }
    clearConversation();
    navigate("/chat");
    setPendingRun(command);
  }
  useEffect(() => {
    if (pendingRun && route.name === "chat" && !sending) {
      const c = pendingRun;
      setPendingRun(null);
      void send(c);
    }
  }); // eslint-disable-line react-hooks/exhaustive-deps

  // Layout A: each space keeps its own conversation, shown on the space page's Chat tab. Opening that tab switches to
  // the space's conversation (a new one the first time). A question asked in a space is queued and sent once the
  // conversation is on screen; the first one carries a short note of what the space is about, and a local-only space
  // (Money) sends /exit first so the whole conversation stays on the local model.
  const space = route.name === "space" ? spaceByKey(route.key) : null;
  const [spaceTab, setSpaceTabState] = useState<SpaceTab>("overview");
  useEffect(() => {
    if (space) setSpaceTabState(localStorage.getItem(spaceTabKey(space.key)) === "chat" ? "chat" : "overview");
  }, [space?.key]); // eslint-disable-line react-hooks/exhaustive-deps
  const setSpaceTab = (t: SpaceTab) => {
    setSpaceTabState(t);
    if (space) localStorage.setItem(spaceTabKey(space.key), t);
  };
  const spaceChat = layoutA && !!space && spaceTab === "chat";
  // The main chat (`[main] enabled`): its Threads panel replaces Tasks in that chat; chats under it get a "Part of Main" bar.
  const [mainOv, reloadMain] = useMainOverview(sending);
  const mainId = layoutA && mainOv?.enabled ? mainOv.session_id : null;
  const isMain = !!mainId && currentId === mainId && !spaceChat;
  const underMain = !!mainId && !isMain && sessions.find((s) => s.session_id === currentId)?.parent === mainId;
  const [mainTab, setMainTab] = useState<"chat" | "threads">("chat");
  // Three levels (`[main] levels`): every chat has a Threads list. On a computer it's a tab in the right panel (C9),
  // with a thin rail when the panel is closed; on a phone it's the Chat / Threads tabs.
  const levels = !!mainId && !!mainOv?.levels;
  const [threads, reloadThreads] = useChatThreads(currentId, levels && (route.name === "chat" || spaceChat), sending);
  const [panelTab, setPanelTabState] = useState<PanelTab>(() => (localStorage.getItem("loki.panel.tab") === "details" ? "details" : "threads"));
  const setPanelTab = (t: PanelTab) => { setPanelTabState(t); localStorage.setItem("loki.panel.tab", t); };
  const [panelClosed, setPanelClosedState] = useState(() => localStorage.getItem("loki.panel.closed") === "1");
  const setPanelClosed = (c: boolean) => { setPanelClosedState(c); localStorage.setItem("loki.panel.closed", c ? "1" : "0"); };
  const threadsOn = levels && !!threads?.enabled;
  const spaceWaiting = mainOv?.space_waiting ?? {};
  const parentId = sessions.find((s) => s.session_id === currentId)?.parent ?? null;
  const parentSpace = levels ? Object.entries(mainOv?.spaces ?? {}).find(([, id]) => id === parentId)?.[0] ?? null : null;
  const showChat = route.name === "chat" || spaceChat;
  const [spaceQueue, setSpaceQueue] = useState<string[]>([]);
  useEffect(() => {
    if (!spaceChat || !space || sending) return;
    // Three levels: the server owns each space's one chat, so every device opens the same one. This browser's old chat
    // for the space is handed over once (adopted if the server has none). A new Money or Mail chat starts local on the
    // server, so no /exit is sent for it.
    if (levels) {
      const key = space.key;
      void getSpaceChat(key, scopeSession(key)).then((id) => {
        setScopeSession(key, id);
        markScopeStarted(key);
        if (id !== getCurrentSessionId()) {
          switchSession(id);
          setCurrentId(id);
          setError(null);
          setHistory([]);
          reloadHistory();
          refreshEngines();
        }
      }).catch(() => {});
      return;
    }
    const sid = scopeSession(space.key);
    if (sid) {
      if (sid !== getCurrentSessionId()) {
        switchSession(sid);
        setCurrentId(sid);
        setError(null);
        setHistory([]);
        reloadHistory();
        refreshEngines();
      }
    } else {
      clearConversation();
      const fresh = getCurrentSessionId();
      if (fresh) setScopeSession(space.key, fresh);
      // A local-only space's new conversation starts with /exit, however it was opened.
      if (space.local) {
        markScopeStarted(space.key);
        setSpaceQueue((q) => (q[0] === "/exit" ? q : ["/exit", ...q]));
      }
    }
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, [spaceChat, space?.key, levels]);
  useEffect(() => {
    if (!spaceChat || !space || sending || remoteBusy || spaceQueue.length === 0) return;
    if (getCurrentSessionId() !== scopeSession(space.key)) return;
    const [next, ...rest] = spaceQueue;
    setSpaceQueue(rest);
    void send(next);
  }); // eslint-disable-line react-hooks/exhaustive-deps
  function askInSpace(sp: SpaceA, text: string) {
    if (sending || remoteBusy) return;
    if (route.name !== "space" || route.key !== sp.key) navigate(`/s/${sp.key}`);
    localStorage.setItem(spaceTabKey(sp.key), "chat");
    setSpaceTabState("chat");
    const first = !scopeStarted(sp.key);
    markScopeStarted(sp.key);
    setSpaceQueue(first && sp.local ? ["/exit", text] : [text]);
  }
  const liveRun: LiveRun = sending || remoteBusy
    ? { title: history.filter((t) => t.role === "user").slice(-1)[0]?.content.slice(0, 80) || "Loki is working", status: liveStatus ?? (sending ? "working" : "working on another device"), elapsedSec, steps: live?.length ?? 0, onOpen: () => { if (!spaceChat) navigate(currentId ? `/chat/${encodeURIComponent(currentId)}` : "/chat"); } }
    : null;
  // "/" suggestions: shown while the first word of the input is being typed.
  const slashQuery = !slashDismissed && /^\/[a-z0-9_-]*$/i.test(input) ? input.slice(1).toLowerCase() : null;
  const slashMatches =
    slashQuery === null
      ? []
      : [
          ...commands.filter((c) => c.name.startsWith(slashQuery)),
          ...commands.filter((c) => !c.name.startsWith(slashQuery) && (c.name.includes(slashQuery) || c.description.toLowerCase().includes(slashQuery))),
        ].slice(0, 8);

  function pickSlash(c: SlashCommand) {
    setInput(`/${c.name} `);
    setSlashIndex(0);
    textareaRef.current?.focus();
  }

  const visibleHistory = history.slice(clearedCount);

  function patchTurn(globalIndex: number, patch: Partial<Turn>) {
    setHistory((h) => h.map((t, i) => (i === globalIndex ? { ...t, ...patch } : t)));
  }

  /** Regenerate: ask the same question again (optionally on another model). The earlier answer
   * stays in the conversation — the transcript is append-only. */
  async function redo(globalIndex: number, engineId: string | null) {
    const q = [...history.slice(0, globalIndex)].reverse().find((t) => t.role === "user");
    if (!q || sending || remoteBusy) return;
    if (engineId) {
      try {
        await setEngine(engineId, "session");
        refreshEngines();
      } catch (e) {
        setError(String(e));
        return;
      }
    }
    send(q.content.replace(/\n\n📎 screenshot attached$/, ""));
  }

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
  }, [history, live]);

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
    if (!sending && !remoteBusy) {
      setElapsedSec(0);
      return;
    }
    const start = Date.now();
    const id = setInterval(() => setElapsedSec(Math.floor((Date.now() - start) / 1000)), 1000);
    return () => clearInterval(id);
  }, [sending, remoteBusy]);

  /** Folds one stream event into the live blocks. Returns the new blocks (immutably). */
  function applyEvent(blocks: Block[], ev: StreamEvent): Block[] {
    switch (ev.type) {
      case "text_delta": {
        const last = blocks[blocks.length - 1];
        if (last && last.kind === "text") return [...blocks.slice(0, -1), { kind: "text", text: last.text + ev.text }];
        return [...blocks, { kind: "text", text: ev.text }];
      }
      case "reset":
        return [];
      case "resolved":
        // Answered on another device: stop asking here.
        return blocks.map((b) =>
          b.kind === "permission" && b.id === ev.id && b.status === "pending" ? { ...b, status: "resolved" as const } : b,
        );
      case "tool_start":
        return [...blocks, { kind: "tool", id: ev.id, name: ev.name, input: ev.input }];
      case "permission_request":
        return [
          ...blocks,
          { kind: "permission", id: ev.id, tool: ev.tool, input: ev.input, status: "pending" as const },
        ];
      case "tool_result":
        return blocks.map((b) =>
          b.kind === "tool" && b.id === ev.id ? { ...b, result: ev.content, isError: ev.is_error } : b,
        );
      default:
        return blocks;
    }
  }

  /** The user's answer to a pending approval card. */
  function answerPermission(id: string, allow: boolean, always: boolean, edits?: Record<string, string>) {
    const block = liveRef.current.find((b) => b.kind === "permission" && b.id === id);
    if (!block || block.kind !== "permission") return;
    if (allow && always) addPermissionRule(block.tool, block.input).catch((e) => setError(String(e)));
    setLiveBlocks(
      liveRef.current.map((b) =>
        b.kind === "permission" && b.id === id ? { ...b, status: allow ? ("allowed" as const) : ("denied" as const) } : b,
      ),
    );
    respondBridge(id, edits && allow ? { allow, input: edits } : { allow }).catch((e) => setError(String(e)));
  }

  /** Events common to our own turn and a turn another client is running here. */
  function handleLiveEvent(ev: StreamEvent) {
    const blocks = liveRef.current;
    // An approval is waiting and this window isn't in front: say so (the tool's name only, never its content).
    if (ev.type === "permission_request" && getAlertPrefs().desktop && (document.hidden || !document.hasFocus())) {
      const what = ev.tool.replace(/^mcp__/, "").replace(/__/g, " · ");
      const id = ev.id;
      // A draft is checked and edited in the chat before it goes: its notification only opens the chat.
      // In the desktop app other approvals carry Allow / Deny buttons; a click on it opens the chat.
      if (isDraftTool(ev.tool)) void desktopNotify("Loki has a draft for you", what, () => navigate("/chat"));
      else void desktopAsk("Loki needs your approval", what, [["allow", "Allow"], ["deny", "Deny"]]).then((pick) => {
        if (pick === undefined) return void desktopNotify("Loki needs your approval", what, () => navigate("/chat"));
        if (pick === "default") return navigate("/chat");
        if (pick !== "allow" && pick !== "deny") return;
        // Only if it is still waiting: it may have been answered in the window or on another device meanwhile.
        const b = liveRef.current.find((x) => x.kind === "permission" && x.id === id);
        if (b && b.kind === "permission" && b.status === "pending") answerPermission(id, pick === "allow", false);
      });
    }
    switch (ev.type) {
      case "status":
        setLiveStatus(ev.message);
        return;
      case "usage":
        setUsage(ev.info);
        return;
      case "device_request":
        // Run it on this machine (desktop app) and hand the result back to the server. Only
        // clients that declared `device_fs` are ever sent one.
        runDeviceTool(ev.name, ev.input)
          .then((r) => respondBridge(ev.id, r))
          .catch((e) => setError(String(e)));
        return;
      case "permission_auto":
        // Answered on the server by a saved always-allow rule; show it happened.
        setLiveBlocks([
          ...blocks,
          { kind: "permission", id: `auto-${blocks.length}`, tool: ev.tool, input: ev.input, status: "allowed", auto: true },
        ]);
        return;
      default: {
        const next = applyEvent(blocks, ev);
        if (next !== blocks) setLiveBlocks(next);
      }
    }
  }

  // Mirror: while we aren't sending, stay attached to this conversation so a turn started from
  // another client shows up live here, and its approval prompts can be answered from here.
  useEffect(() => {
    if (!loggedIn || !currentId || sending) return;
    const ctl = new AbortController();
    const me = getClientId();
    watchSession(
      currentId,
      (ev) => {
        if (ev.type === "hello" || ev.type === "started") return;
        if (ev.type === "user_message") {
          if (ev.client_id === me) return;
          setHistory((h) => [...h, { role: "user", content: ev.text }]);
          setLiveBlocks([]);
          setRemoteBusy(true);
        } else if (ev.type === "done" || ev.type === "error") {
          setRemoteBusy(false);
          setLive(null);
          liveRef.current = [];
          setLiveStatus(null);
          if (ev.type === "error") setError(ev.message);
          else {
            reloadHistory();
            refreshSessions();
          }
        } else {
          // An approval replayed on reconnect means a turn is still waiting on us.
          if (ev.type === "permission_request") setRemoteBusy(true);
          if (liveRef.current.length === 0 && live === null) setLiveBlocks([]);
          handleLiveEvent(ev);
        }
      },
      ctl.signal,
    ).catch(() => {});
    return () => ctl.abort();
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, [loggedIn, currentId, sending]);

  // Coming back to the page (or the network returning): resync from the server, since the
  // phone may have suspended us mid-turn.
  useEffect(() => {
    const resync = () => {
      if (document.visibilityState === "hidden" || abortRef.current !== null) return;
      reloadHistory();
      refreshSessions();
    };
    document.addEventListener("visibilitychange", resync);
    window.addEventListener("online", resync);
    window.addEventListener("pageshow", resync);
    return () => {
      document.removeEventListener("visibilitychange", resync);
      window.removeEventListener("online", resync);
      window.removeEventListener("pageshow", resync);
    };
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, []);

  function stop() {
    if (queue.length > 0) setQueuePaused(true);
    abortRef.current?.abort();
    cancelTurn();
    if (!abortRef.current) {
      // A turn another device started: no stream of ours to close, so reset the view ourselves.
      setRemoteBusy(false);
      setLive(null);
      liveRef.current = [];
      setLiveStatus(null);
      window.setTimeout(reloadHistory, 600);
    }
  }

  // Esc stops a running reply (the textarea is disabled while sending, so listen on window).
  useEffect(() => {
    if (!sending && !remoteBusy) return;
    const onKey = (e: KeyboardEvent) => {
      if (e.key === "Escape") stop();
    };
    window.addEventListener("keydown", onKey);
    return () => window.removeEventListener("keydown", onKey);
  }, [sending, remoteBusy]);

  // Send the next queued message once the current reply is done (only for the conversation it was typed in).
  useEffect(() => {
    if (sending || remoteBusy || queuePaused) return;
    const sid = getCurrentSessionId() ?? "";
    const next = queue.find((q) => q.sid === sid);
    if (!next) return;
    setQueue((q) => q.filter((x) => x.id !== next.id));
    void send(next.text);
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, [sending, remoteBusy, queue, queuePaused]);

  // The ✓ in the tab title clears when you come back.
  useEffect(() => {
    const clear = () => {
      if (!document.hidden) document.title = document.title.replace(/^✓ /, "");
    };
    document.addEventListener("visibilitychange", clear);
    window.addEventListener("focus", clear);
    return () => {
      document.removeEventListener("visibilitychange", clear);
      window.removeEventListener("focus", clear);
    };
  }, []);

  async function send(override?: string) {
    const typed = (override ?? input).trim();
    const withPhotos = override === undefined && photos.length > 0;
    if (!typed && !withPhotos) return;
    const message = typed || "(photo)";
    if ((sending || remoteBusy) && withPhotos) {
      setError("Photos send once Loki finishes this reply — they'll wait here.");
      return;
    }
    if (sending || remoteBusy) {
      // A reply is still running: queue this one instead of dropping it.
      setQueue((q) => [...q, { id: Date.now() + Math.random(), sid: getCurrentSessionId() ?? "", text: message }]);
      if (override === undefined) setInput("");
      return;
    }
    if (message.toLowerCase() === "/clear") {
      setInput("");
      clearConversation();
      return;
    }
    const sentPhotos = withPhotos ? photos.map(photoData) : [];
    const images = [...(pendingScreenshot ? [pendingScreenshot] : []), ...sentPhotos];
    if (override === undefined) setInput("");
    setPendingScreenshot(null);
    if (withPhotos) setPhotos([]);
    setError(null);
    const note = [pendingScreenshot ? "screenshot" : "", sentPhotos.length ? `${sentPhotos.length} photo${sentPhotos.length > 1 ? "s" : ""}` : ""].filter(Boolean).join(" + ");
    setHistory((h) => [...h, { role: "user", content: images.length ? `${typed}${typed ? "\n\n" : ""}📎 ${note} attached` : message, at: nowStamp() }]);
    setSending(true);
    setLiveBlocks([]);
    setLiveStatus(null);
    const controller = new AbortController();
    abortRef.current = controller;
    let blocks: Block[] = [];
    let finished = false;
    try {
      // A space's chat answers from its page: the page's current data goes in front of the question (not shown here).
      const page = spaceChat && space && !message.startsWith("/") && (!space.local || forceLocal) ? await pageContext(space, needs.data) : "";
      await streamMessage(
        page + message,
        images,
        (ev) => {
          blocks = liveRef.current; // approvals answered by click update this ref between events
          if (ev.type === "error") throw new Error(ev.message);
          else if (ev.type === "user_message") return; // our own echo
          else if (ev.type === "done") {
            finished = true;
            const hasText = blocks.some((b) => b.kind === "text" && b.text.trim());
            const final = hasText ? blocks : [...blocks, { kind: "text" as const, text: ev.reply }];
            setHistory((h) => [
              ...h,
              { role: "assistant", content: ev.reply, via: ev.via, note: ev.note ?? undefined, blocks: final, at: nowStamp() },
            ]);
            setInRoutineMode(ev.in_routine_mode);
            setForceLocal(ev.force_local);
            setCurrentId(ev.session_id);
            refreshSessions();
          } else {
            handleLiveEvent(ev);
          }
        },
        controller.signal,
        spaceChat && space ? space.key : undefined,
        originRef.current,
      );
      originRef.current = undefined;
      if (!finished && !controller.signal.aborted) throw new DroppedStream();
    } catch (e) {
      if (controller.signal.aborted) {
        // Stop pressed: keep what streamed so far, marked as interrupted.
        blocks = liveRef.current;
        const text = blocks.filter((b) => b.kind === "text").map((b) => (b as { text: string }).text).join("\n\n");
        setHistory((h) => [...h, { role: "assistant", content: text, blocks, stopped: true, at: nowStamp() }]);
      } else if (e instanceof DroppedStream || e instanceof TypeError) {
        // The connection dropped (phone left the page, network blip) — not a failed turn. It
        // keeps running on the server; pick it back up from there.
        recoverTimer.current = window.setTimeout(reloadHistory, 800);
      } else {
        setError(String(e instanceof Error ? e.message : e));
      }
    } finally {
      setSending(false);
      setLive(null);
      liveRef.current = [];
      setLiveStatus(null);
      const wasStopped = abortRef.current?.signal.aborted ?? false;
      abortRef.current = null;
      if (!wasStopped) announceDone(finished);
    }
  }

  /** "Loki finished" while you're elsewhere in the app, in another tab, or on another window. */
  function announceDone(ok: boolean) {
    const prefs = getAlertPrefs();
    const looking = routeRef.current.name === "chat" && !document.hidden && document.hasFocus();
    if (looking) return;
    const sid = getCurrentSessionId() ?? "";
    const title = sessionsRef.current.find((s) => s.session_id === sid)?.title ?? "your conversation";
    const open = () => navigate(sid ? `/chat/${encodeURIComponent(sid)}` : "/chat");
    if (prefs.toast) setToast({ id: Date.now(), kind: ok ? "ok" : "error", text: ok ? "Loki finished" : "Loki stopped with a problem", detail: title, action: { label: "View", run: open } });
    if (prefs.sound) playChime();
    if (prefs.desktop && (document.hidden || !document.hasFocus())) desktopNotify(ok ? "Loki finished" : "Loki hit a problem", title, open);
    if (document.hidden) document.title = `✓ ${document.title.replace(/^✓ /, "")}`;
  }

  if (!loggedIn) {
    return <Login onSuccess={() => setLoggedIn(true)} />;
  }

  // The Start page stands alone (a browser home page): none of the chat chrome.
  if (route.name === "start") return <StartPage />;
  return (
    <div className={layoutA ? `loki-app layout-a${route.name === "chat" || route.name === "space" ? "" : " la-wide"}${threadsOn && showChat && panelClosed ? " rp-closed" : ""}` : "loki-app has-rail"}>
      {layoutA ? <SideMenu route={route} path={path} data={needs.data} sessions={sessions} currentId={currentId} main={mainId ? { id: mainId, waiting: mainOv?.waiting ?? 0 } : null} spaceWaiting={levels ? spaceWaiting : undefined} onNew={() => { if (sending) return; clearConversation(); navigate("/chat"); }} /> : <Rail route={route} data={needs.data} onTroubleshoot={() => setShowTroubleshoot(true)} />}
      {layoutA && <BottomTabs route={route} path={path} data={needs.data} />}
      <div className="edge-art" aria-hidden="true" />
      {!layoutA && route.name === "chat" && sidebarOpen && <div className="loki-sidebar-backdrop" onClick={closeDrawerIfNarrow} aria-hidden="true" />}
      {!layoutA && route.name === "chat" && sidebarOpen && (
        <aside className="loki-sidebar">
          <div className="loki-sidebar-head">
            <button type="button" className="loki-new-chat" onClick={() => {
                if (sending) return;
                clearConversation();
                closeDrawerIfNarrow();
              }}
              disabled={sending}
            >
              + New chat
            </button>
            <button type="button" className="loki-sidebar-collapse" onClick={toggleSidebar} title="Hide conversations (Ctrl+B)" aria-label="Hide conversations">
              <svg viewBox="0 0 24 24" width="18" height="18" fill="none" stroke="currentColor" strokeWidth="1.8" strokeLinecap="round" strokeLinejoin="round" aria-hidden="true"><rect x="3" y="4" width="18" height="16" rx="2" /><path d="M9 4v16M16 10l-2 2 2 2" /></svg>
            </button>
          </div>
          <div className="loki-session-list">
            {sessions.length === 0 && <div className="loki-session-empty">No saved conversations yet.</div>}
            {sessions.map((sess) => (
              <div key={sess.session_id} className="loki-session-row">
                <button
                  type="button"
                  className={`loki-session ${sess.session_id === currentId ? "loki-session-active" : ""}`}
                  onClick={() => openSession(sess.session_id)}
                  disabled={sending}
                  title={sess.title}
                >
                  <span className="loki-session-title">{sess.title}</span>
                  <span className="loki-session-meta">{sess.updated ? relativeTime(sess.updated) : ""}</span>
                </button>
                {sess.turns > 0 && (
                  <button type="button" className="loki-session-rename" onClick={() => promptRename(sess)} title="Rename" aria-label={`Rename ${sess.title}`}>
                    ✎
                  </button>
                )}
              </div>
            ))}
          </div>
        </aside>
      )}
    <RunContext.Provider value={runLoki}>
    <RefreshContext.Provider value={needs.refresh}>
    <main className={`loki-shell ${route.name === "home" ? "loki-shell-home" : ""}`}>
      <Toast toast={toast} onClose={() => setToast(null)} />
      {!layoutA && route.name !== "home" && <TopNav route={route} data={needs.data} onTroubleshoot={() => setShowTroubleshoot(true)} />}
      {layoutA && space && <SpaceHeader sp={space} data={needs.data} tab={spaceTab} onTab={setSpaceTab} onAskInSpace={askInSpace} />}
      {layoutA && route.name === "space" && !space && <div className="loki-empty">There's no space called "{route.key}".</div>}
      {layoutA && route.name === "tasks" && <TasksPanel full data={needs.data} refresh={needs.refresh} onAsk={askLoki} run={liveRun} />}
      {layoutA && route.name === "spaces" && <SpacesList data={needs.data} />}
      {!spaceChat && space?.page.route === "brief" && <BriefingPage slug={space.page.slug} data={needs.data} onAsk={(p) => askInSpace(space, p)} />}
      {!spaceChat && space?.page.route === "fitness" && <FitnessPage onAsk={(p) => askInSpace(space, p)} />}
      {!spaceChat && space?.page.route === "library" && <LibraryPage onAsk={(p) => askInSpace(space, p)} />}
      {!spaceChat && space?.page.route === "meeting" && <MeetingPage />}
      {!spaceChat && space?.page.route === "maildash" && <MailDashboard />}
      {!spaceChat && space?.page.route === "newsdash" && <NewsDashboard data={needs.data} onAsk={(p) => askInSpace(space, p)} />}
      {!layoutA && route.name === "home" && <SpaceTabs route={route} data={needs.data} onTroubleshoot={() => setShowTroubleshoot(true)} />}
      {showTroubleshoot && <Troubleshoot onClose={() => setShowTroubleshoot(false)} />}
      {showCtx && ctxReport && currentId && (
        <ContextPanel sessionId={currentId} report={ctxReport} onClose={() => setShowCtx(false)} onChanged={setCtxReport} onCompact={() => void send("/compact")} />
      )}
      {route.name === "home" && <HomePage data={needs.data} error={needs.error} onAsk={askLoki} refresh={needs.refresh} />}
      {route.name === "routine" && <Form key={route.kind} name={route.kind} />}
      {route.name === "routines" && <RoutinesPage />}
      {route.name === "breach" && <BreachWatch focus={route.id} onBrief={runLoki} />}
      {route.name === "day" && <DayPage date={route.date} today={needs.data?.date ?? ""} onAsk={askLoki} />}
      {route.name === "needs" && <NeedsPage data={needs.data} error={needs.error} refresh={needs.refresh} onAsk={askLoki} />}
      {route.name === "needslist" && <NeedsYouPage onAsk={askLoki} />}
      {route.name === "brief" && <BriefingPage slug={route.slug} data={needs.data} onAsk={askLoki} />}
      {route.name === "mailreview" && <MailReviewPage onAsk={askLoki} />}
      {route.name === "maildash" && <MailDashboard />}
      {route.name === "newsdash" && <NewsDashboard data={needs.data} onAsk={askLoki} />}
      {route.name === "leadsdash" && <LeadsDashboard onAsk={askLoki} />}
      {route.name === "meeting" && <MeetingPage sessionId={route.id} />}
      {route.name === "fitness" && <FitnessPage view={route.view} onAsk={askLoki} />}
      {route.name === "improve" && <div className="loki-improve"><Lessons /><Reports /></div>}
      {route.name === "reports" && <Reports />}
      {route.name === "lessons" && <Lessons />}
      {route.name === "settings" && <Settings />}
      {route.name === "library" && <LibraryPage path={route.path} onAsk={askLoki} />}
      {showChat && (
        <>
      <div className="loki-chat-toolbar">
        {!layoutA && !sidebarOpen && (
          <button type="button" className="loki-sidebar-toggle" onClick={toggleSidebar} title="Show conversations (Ctrl+B)" aria-label="Show conversations">
            <svg viewBox="0 0 24 24" width="16" height="16" fill="none" stroke="currentColor" strokeWidth="1.8" strokeLinecap="round" strokeLinejoin="round" aria-hidden="true"><rect x="3" y="4" width="18" height="16" rx="2" /><path d="M9 4v16M14 10l2 2-2 2" /></svg>
            Conversations
          </button>
        )}
        <button type="button" className={`loki-chipbtn loki-opts-btn${showOpts ? " on" : ""}`} aria-expanded={showOpts} onClick={toggleOpts}>
          Options {showOpts ? "▴" : "▾"}
        </button>
        {showOpts && (
          <span className="loki-subtitle">
            {engineList?.summary ?? "Auto"}
            {usageChip(usage)}
            <ContextChip report={ctxReport} onClick={() => setShowCtx(true)} />
          </span>
        )}
        {showOpts && layoutA && mainOv?.enabled && currentId && !isMain && !spaceChat && (
          <button type="button" className="loki-chipbtn" onClick={() => void setMainChat(currentId).then(reloadMain)} title="Other chats will report to this one">
            Make this the main chat
          </button>
        )}
      </div>
      {parentSpace && (
        <div className="mc-bar">
          Part of {spaceByKey(parentSpace)?.label ?? parentSpace} · <button type="button" onClick={() => openSpaceChat(parentSpace)}>back</button>
        </div>
      )}
      {underMain && !parentSpace && (
        <div className="mc-bar">
          Part of Main · <button type="button" onClick={() => navigate(`/chat/${encodeURIComponent(mainId!)}`)}>back</button>
        </div>
      )}
      {(isMain || threadsOn) && (
        <div className="mc-tabs" role="tablist" aria-label="Chat and threads">
          <button type="button" role="tab" aria-selected={mainTab === "chat"} className={mainTab === "chat" ? "on" : ""} onClick={() => setMainTab("chat")}>Chat</button>
          <button type="button" role="tab" aria-selected={mainTab === "threads"} className={mainTab === "threads" ? "on" : ""} onClick={() => setMainTab("threads")}>Threads{(threadsOn ? threads?.waiting : mainOv?.waiting) ? ` (${threadsOn ? threads?.waiting : mainOv?.waiting})` : ""}</button>
        </div>
      )}
      {threadsOn && mainTab === "threads" && threads && <aside className="tp mp tp-full" aria-label="Threads"><ThreadsList ov={threads} refresh={reloadThreads} /></aside>}
      {!threadsOn && isMain && mainTab === "threads" && mainOv && <MainPanel ov={mainOv} refresh={reloadMain} full />}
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
      <UiSendContext.Provider value={(t: string) => void send(t)}>
      <div className={`loki-messages${(isMain || threadsOn) && mainTab === "threads" ? " mc-hide" : ""}`}>
        {spaceChat && visibleHistory.length === 0 && clearedCount === 0 && !live && space && (
          <div className="loki-empty">This is the {space.label} chat. Ask anything about {space.scope.split(":")[0]}; it stays in this space{space.local ? " and on the local model" : ""}.</div>
        )}
        {!spaceChat && visibleHistory.length === 0 && clearedCount === 0 && !live && (
          <ChatLanding sessions={sessions} onSuggest={(t) => setInput(t)} />
        )}
        {visibleHistory.length === 0 && clearedCount > 0 && (
          <div className="loki-empty">Screen cleared — the conversation is still there, just hidden.</div>
        )}
        {visibleHistory.map((turn, i) => (
          <div key={clearedCount + i} className={`loki-turn loki-turn-${turn.role}`}>
            <div className="loki-turn-role">
              {turn.role === "user" ? "You" : "Loki"}
              {turn.role === "assistant" && viaBadge(turn.via)}
              {turn.stopped && <span className="loki-stopped-tag">stopped</span>}
              {turn.at && (
                <time className="loki-turn-time" title={turn.at}>
                  {formatStamp(turn.at)}
                </time>
              )}
            </div>
            {turn.note && <div className="loki-turn-note">{turn.note}</div>}
            {turn.blocks ? <BlockList blocks={turn.blocks} /> : <Markdown text={turn.content} />}
            {turn.role === "assistant" && turn.content && (
              <TurnActions
                turn={turn}
                index={clearedCount + i}
                isLast={clearedCount + i === history.length - 1}
                busy={sending || remoteBusy}
                engineList={engineList}
                onChange={(patch) => patchTurn(clearedCount + i, patch)}
                onRedo={(eng) => redo(clearedCount + i, eng)}
              />
            )}
          </div>
        ))}
        {layoutA && (sending || remoteBusy) && (
          <div className="loki-turn loki-turn-assistant loki-live">
            <div className="loki-turn-role">Loki</div>
            <ThreadCard status={liveStatus ?? ""} elapsedSec={elapsedSec} steps={live?.length ?? 0} remote={!sending} onStop={!sending ? stop : undefined}>
              {live && live.length > 0 && <BlockList blocks={live} onAnswer={answerPermission} />}
            </ThreadCard>
          </div>
        )}
        {!layoutA && (sending || remoteBusy) && (
          <div className="loki-turn loki-turn-assistant loki-live">
            <div className="loki-turn-role">Loki</div>
            {liveStatus && <div className="loki-turn-note">{liveStatus}</div>}
            {live && live.length > 0 && <BlockList blocks={live} onAnswer={answerPermission} />}
            <div className="loki-thinking">
              <span className="loki-spinner" /> {sending ? `working… ${elapsedSec}s` : `working on another device… ${elapsedSec}s`}
              {!sending && (
                <button type="button" className="loki-stop loki-stop-inline" onClick={stop} title="Stop this reply">
                  ■ Stop
                </button>
              )}
            </div>
          </div>
        )}
        {error && <div className="loki-error">Error: {error}</div>}
        <div ref={bottomRef} />
      </div>
      </UiSendContext.Provider>
      {voiceOpen && (
        <VoiceMode
          engines={(engineList?.engines ?? []).filter((en) => en.id !== "claude-code" && !/ocr/i.test(en.id)).map((en) => ({ id: en.id, label: en.label, cloud: en.cloud }))}
          engine={engineList?.session ?? "auto"}
          onEngine={(id) => chooseEngine(id, "session")}
          busy={sending || remoteBusy}
          live={live}
          historyLength={history.length}
          lastAssistant={(() => {
            for (let i = history.length - 1; i >= 0; i--) if (history[i].role === "assistant") return { index: i, text: history[i].content };
            return null;
          })()}
          send={(t) => void send(t)}
          stop={stop}
          answer={(id, allow) => answerPermission(id, allow, false)}
          onClose={() => setVoiceOpen(false)}
        />
      )}

      {photos.length > 0 && (
        <div className="loki-photos-pending" aria-label="Photos to send">
          {photos.map((src, i) => (
            <span key={i} className="loki-photo-thumb">
              <img src={src} alt={`Photo ${i + 1}`} />
              <button type="button" aria-label={`Remove photo ${i + 1}`} title="Remove" onClick={() => setPhotos((p) => p.filter((_, j) => j !== i))}>×</button>
            </span>
          ))}
        </div>
      )}

      {pendingScreenshot && (
        <div className="loki-screenshot-pending">
          📎 Screenshot attached — will send with your next message.{" "}
          <button type="button" onClick={() => setPendingScreenshot(null)}>
            Remove
          </button>
        </div>
      )}

      {engineList && !showOpts && engineList.warning && engineList.engines.some((en) => en.id === (engineList.session ?? engineList.default) && !en.cloud) && (
        <div className="loki-engine-warn" role="alert">⚠ {engineList.warning} Open Options to pick a ☁ model, or wait.</div>
      )}
      {engineList && showOpts && (
        <div className="loki-engine-row">
          <label className="loki-engine-chip" title="Model for this conversation">
            <span className="loki-sr">Model</span>
            {(() => {
              const cur = engineList.engines.find((en) => en.id === (engineList.session ?? engineList.default));
              return cur?.id === "auto" ? <IconAuto /> : cur?.cloud ? <IconCloud /> : <IconLock />;
            })()}
            <select
              value={engineList.session ?? engineList.default}
              onChange={(e) => chooseEngine(e.currentTarget.value, "session")}
              disabled={sending}
              title="Which model answers this conversation. Auto lets Loki choose and fail over."
            >
              {engineList.engines.map((en) => (
                <option key={en.id} value={en.id}>
                  {en.label}{en.id === "auto" ? "" : en.cloud ? " · cloud" : " · local"}{!en.cloud && engineList.warning ? " (busy)" : ""}
                </option>
              ))}
            </select>
          </label>
          {(engineList.session ?? engineList.default) !== engineList.default && (
            <button type="button" onClick={() => chooseEngine(engineList.session as string, "default")} disabled={sending}>
              Make default
            </button>
          )}
          {engineList.session && (
            <button type="button" onClick={() => chooseEngine("auto", "session")} disabled={sending}>
              Back to default
            </button>
          )}
          {engineList.warning && engineList.engines.some((en) => en.id === (engineList.session ?? engineList.default) && !en.cloud) && (
            <div className="loki-engine-warn" role="alert">
              ⚠ {engineList.warning} Pick a ☁ model to avoid the local one, or wait.
            </div>
          )}
        </div>
      )}

      {slashMatches.length > 0 && (
        <div className="loki-slash" role="listbox" aria-label="Commands">
          {slashMatches.map((c, i) => (
            <button
              type="button"
              key={c.name}
              role="option"
              aria-selected={i === slashIndex}
              className={i === slashIndex ? "loki-slash-active" : ""}
              onMouseDown={(e) => e.preventDefault()}
              onClick={() => pickSlash(c)}
            >
              <span className="loki-slash-name">/{c.name}</span>
              <span className="loki-slash-desc">{c.description}</span>
            </button>
          ))}
        </div>
      )}

      {(queue.some((q) => q.sid === queueSid) || queuePaused) && (
        <div className="loki-queue" aria-label="Queued messages">
          <span className={queuePaused ? "loki-queue-paused" : ""}>{queuePaused ? "Queue paused:" : "Queued next:"}</span>
          {queue.filter((q) => q.sid === queueSid).map((q) => (
            <span className="loki-queue-item" key={q.id} title={q.text}>
              <span>{q.text}</span>
              <button type="button" onClick={() => setQueue((all) => all.filter((x) => x.id !== q.id))} aria-label="Remove from the queue">✕</button>
            </span>
          ))}
          {queuePaused && <button type="button" onClick={() => setQueuePaused(false)}>Resume</button>}
          {queue.some((q) => q.sid === queueSid) && <button type="button" onClick={() => { setQueue((all) => all.filter((x) => x.sid !== queueSid)); setQueuePaused(false); }}>Clear</button>}
        </div>
      )}

      <form
        className={`loki-input-row ${input.trim() ? "has-text" : ""}`}
        onSubmit={(e) => {
          e.preventDefault();
          send();
        }}
      >
        {screenCaptureAvailable && (
          <button
            type="button"
            className="loki-icon-btn"
            aria-label="Attach a screenshot"
            title="Attach a screenshot of your screen to the next message"
            disabled={capturing || sending}
            onClick={captureForNextMessage}
          >
            {capturing ? "…" : <IconCamera />}
          </button>
        )}
        <button
          type="button"
          className="loki-photo-btn loki-icon-btn"
          title="Add photos"
          aria-label="Add photos"
          disabled={sending || photos.length >= MAX_PHOTOS}
          onClick={() => photoInputRef.current?.click()}
        >
          <IconPhoto />
        </button>
        <input
          ref={photoInputRef}
          type="file"
          accept="image/*"
          multiple
          hidden
          onChange={(e) => {
            const files = e.currentTarget.files;
            if (files) void addPhotos(Array.from(files));
            e.currentTarget.value = "";
          }}
        />
        <button
          type="button"
          className="loki-voice-open loki-icon-btn"
          title="Voice mode: talk with Loki out loud"
          aria-label="Open voice mode"
          onClick={() => setVoiceOpen(true)}
        >
          <IconVoice />
        </button>
        <Mic
          disabled={sending || remoteBusy}
          onError={(m) => setError(m)}
          onText={(t) => {
            setInput((cur) => (cur.trim() ? `${cur.trimEnd()} ${t}` : t));
            textareaRef.current?.focus();
          }}
        />
        <textarea
          ref={textareaRef}
          autoFocus
          rows={1}
          value={input}
          onPaste={(e) => {
            const imgs = Array.from(e.clipboardData.files).filter((f) => f.type.startsWith("image/"));
            if (imgs.length) {
              e.preventDefault();
              void addPhotos(imgs);
            }
          }}
          onChange={(e) => {
            setInput(e.currentTarget.value);
            setSlashIndex(0);
            setSlashDismissed(false);
          }}
          onKeyDown={(e) => {
            if (slashMatches.length > 0) {
              if (e.key === "ArrowDown" || e.key === "ArrowUp") {
                e.preventDefault();
                const n = slashMatches.length;
                setSlashIndex((i) => (e.key === "ArrowDown" ? (i + 1) % n : (i - 1 + n) % n));
                return;
              }
              const chosen = slashMatches[Math.min(slashIndex, slashMatches.length - 1)];
              const typedExactly = slashQuery === chosen.name;
              if (e.key === "Tab" || (e.key === "Enter" && !e.shiftKey && !typedExactly)) {
                e.preventDefault();
                pickSlash(chosen);
                return;
              }
              if (e.key === "Escape") {
                e.preventDefault();
                setSlashDismissed(true);
                return;
              }
            }
            // Enter sends; Shift+Enter inserts a newline (the browser does that on its own —
            // only intercept the plain-Enter case, don't preventDefault the shifted one).
            // On a phone (coarse pointer) Enter is a newline and the Send button is the only way to
            // send; there's no Shift key to lean on.
            if (e.key === "Enter" && !e.shiftKey && !isTouchDevice()) {
              e.preventDefault();
              send();
            }
          }}
          placeholder={
            sending || remoteBusy
              ? "Loki is working — type here to queue your next message…"
              : forceLocal
              ? `Local-only — type /exit to go back to Claude, or /clear for a new conversation...${isTouchDevice() ? "" : " (Shift+Enter for a new line)"}`
              : isTouchDevice()
                ? "Message Loki…"
                : "Message Loki, or type /exit to force local-only, /clear to start over... (Shift+Enter for a new line)"
          }
        />
        {sending && (
          <button type="submit" className="loki-queue-btn" disabled={!input.trim()} title="Send this after the current reply finishes" aria-label="Queue message">
            <IconQueue />
          </button>
        )}
        {sending ? (
          <button type="button" className="loki-stop" onClick={stop} title="Stop this reply (Esc)" aria-label="Stop">
            <IconStop />
          </button>
        ) : (
          <button type="submit" className="loki-send" disabled={!input.trim() && !photos.length} title={remoteBusy ? "Queue" : "Send"} aria-label={remoteBusy ? "Queue message" : "Send"}>
            {remoteBusy ? <IconQueue /> : <IconSend />}
          </button>
        )}
      </form>
        </>
      )}
    </main>
    {layoutA && (() => {
      const details = space
        ? <SpacePanel sp={space} data={needs.data} onTroubleshoot={() => setShowTroubleshoot(true)} onAsk={(t) => askInSpace(space, t)} />
        : route.name === "chat" && (isMain && mainOv && !threadsOn
          ? <MainPanel ov={mainOv} refresh={reloadMain} />
          : <TasksPanel data={needs.data} refresh={needs.refresh} onAsk={askLoki} run={liveRun} />);
      return threadsOn && threads && showChat
        ? <RightPanel ov={threads} refresh={reloadThreads} details={details} tab={panelTab} setTab={setPanelTab} collapsed={panelClosed} setCollapsed={setPanelClosed} />
        : details;
    })()}
    </RefreshContext.Provider>
    </RunContext.Provider>
    <CaptureDock />
    <MeetingPill onMeetingPage={route.name === "meeting"} />
    </div>
  );
}

/** "5m ago" / "3h ago" / "2d ago" for the session list. */
function relativeTime(unixSeconds: number): string {
  const secs = Math.max(0, Math.floor(Date.now() / 1000) - unixSeconds);
  if (secs < 90) return "just now";
  if (secs < 3600) return `${Math.round(secs / 60)}m ago`;
  if (secs < 86400) return `${Math.round(secs / 3600)}h ago`;
  return `${Math.round(secs / 86400)}d ago`;
}

export default App;
