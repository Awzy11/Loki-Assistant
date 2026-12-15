/** Calm layout: an opt-in, quieter Loki for days when the screen is too busy (ADHD/ASD-friendly; the owner and Alex, 12/13).
 *  It removes the background art and glow, and Home shows only what's needed to act: today's tasks, what needs you, what's
 *  coming and the week. Nothing is deleted; every page stays reachable from the rail. Remembered per device. */
import { useEffect, useState } from "react";

const KEY = "loki-calm";
const apply = (on: boolean) => document.documentElement.classList.toggle("calm", on);
apply(localStorage.getItem(KEY) === "1");

export function useCalm(): [boolean, () => void] {
  const [on, setOn] = useState(() => localStorage.getItem(KEY) === "1");
  useEffect(() => {
    apply(on);
    localStorage.setItem(KEY, on ? "1" : "0");
  }, [on]);
  return [on, () => setOn((v) => !v)];
}
