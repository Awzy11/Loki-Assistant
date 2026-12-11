/** "A turn finished while I'm not looking at the chat" alerts, for while the app is open. */
export type AlertPrefs = { toast: boolean; sound: boolean; desktop: boolean };

const KEY = "loki_alerts";
const DEFAULTS: AlertPrefs = { toast: true, sound: false, desktop: true };

export function getAlertPrefs(): AlertPrefs {
  try {
    return { ...DEFAULTS, ...(JSON.parse(localStorage.getItem(KEY) ?? "{}") as Partial<AlertPrefs>) };
  } catch {
    return DEFAULTS;
  }
}

export function setAlertPrefs(p: AlertPrefs) {
  try {
    localStorage.setItem(KEY, JSON.stringify(p));
  } catch {
    // best effort
  }
}

/** A short two-note chime from the Web Audio API (no sound file needed). */
export function playChime() {
  try {
    const Ctx = window.AudioContext ?? (window as unknown as { webkitAudioContext: typeof AudioContext }).webkitAudioContext;
    const ctx = new Ctx();
    [660, 880].forEach((f, i) => {
      const o = ctx.createOscillator();
      const g = ctx.createGain();
      o.frequency.value = f;
      g.gain.setValueAtTime(0.0001, ctx.currentTime + i * 0.16);
      g.gain.exponentialRampToValueAtTime(0.12, ctx.currentTime + i * 0.16 + 0.02);
      g.gain.exponentialRampToValueAtTime(0.0001, ctx.currentTime + i * 0.16 + 0.3);
      o.connect(g).connect(ctx.destination);
      o.start(ctx.currentTime + i * 0.16);
      o.stop(ctx.currentTime + i * 0.16 + 0.32);
    });
  } catch {
    // audio can be blocked until the user has interacted; harmless
  }
}

/** True in the desktop app, whose window can raise real system notifications. */
export async function inDesktopApp(): Promise<boolean> {
  try {
    const { isTauri } = await import("@tauri-apps/api/core");
    return isTauri();
  } catch {
    return false;
  }
}

/**
 * A desktop-app notification with buttons. Resolves to the key of the button pressed, "default" for a click on the
 * notification itself, or null when it was dismissed. Returns undefined when buttons aren't available here (a
 * browser, or a desktop app older than this command), so the caller can fall back to a plain notification.
 */
export async function desktopAsk(title: string, body: string, actions: [string, string][]): Promise<string | null | undefined> {
  try {
    if (!(await inDesktopApp())) return undefined;
    const { invoke } = await import("@tauri-apps/api/core");
    return await invoke<string | null>("notify_choice", { title, body, actions, timeoutSecs: 600 });
  } catch {
    return undefined;
  }
}

/** A system notification: through the desktop app when this is it, otherwise the browser's (if permission was granted). */
export async function desktopNotify(title: string, body: string, onClick: () => void) {
  try {
    if (await inDesktopApp()) {
      const { invoke } = await import("@tauri-apps/api/core");
      await invoke("notify", { title, body });
      return;
    }
    if (typeof Notification === "undefined" || Notification.permission !== "granted") return;
    const n = new Notification(title, { body, icon: "/icon-192.png?v=2", tag: "loki-turn" });
    n.onclick = () => {
      window.focus();
      onClick();
      n.close();
    };
  } catch {
    // not supported here (an older desktop app, or no notification service)
  }
}

export async function askDesktopPermission(): Promise<boolean> {
  try {
    if (await inDesktopApp()) return true;
    if (typeof Notification === "undefined") return false;
    if (Notification.permission === "granted") return true;
    return (await Notification.requestPermission()) === "granted";
  } catch {
    return false;
  }
}
