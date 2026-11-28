import { useEffect } from "react";
import { desktopNotify, getAlertPrefs, inDesktopApp } from "./alerts";
import { navigate } from "./router";
import { getNudges } from "./transport";

const SEEN = "loki_nudges_seen";

function seen(): string[] {
  try {
    return JSON.parse(localStorage.getItem(SEEN) ?? "[]") as string[];
  } catch {
    return [];
  }
}

/** In the desktop app, shows each nudge once as a system notification, including ones sent while the app was closed. */
export function useNudges(loggedIn: boolean) {
  useEffect(() => {
    if (!loggedIn) return;
    let stopped = false;
    let busy = false;
    async function check() {
      if (busy || !getAlertPrefs().desktop || !(await inDesktopApp())) return;
      busy = true;
      try {
        for (const n of await getNudges()) {
          const shown = seen();
          if (stopped || shown.includes(n.id)) continue;
          localStorage.setItem(SEEN, JSON.stringify([...shown, n.id].slice(-30)));
          await desktopNotify(n.title, n.body, () => navigate(n.url));
        }
      } catch {
        // offline or storage unavailable: try again next round
      } finally {
        busy = false;
      }
    }
    void check();
    const timer = window.setInterval(() => void check(), 60_000);
    return () => {
      stopped = true;
      window.clearInterval(timer);
    };
  }, [loggedIn]);
}
