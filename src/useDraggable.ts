import { useCallback, useEffect, useLayoutEffect, useRef, useState, type PointerEvent as ReactPointerEvent } from "react";

type Pos = { x: number; y: number };
const EDGE = 8;

function load(key: string): Pos | null {
  try {
    const p = JSON.parse(localStorage.getItem(key) ?? "null") as Pos | null;
    return p && Number.isFinite(p.x) && Number.isFinite(p.y) ? p : null;
  } catch {
    return null;
  }
}

/** Lets a floating box be dragged by a handle, remembers where, and keeps it on screen. `x` is its left edge and `y` its
 *  bottom edge's distance from the bottom, so a panel that opens grows upward from where the button sits. */
export function useDraggable(key: string, shape: unknown) {
  const ref = useRef<HTMLDivElement>(null);
  const [pos, setPos] = useState<Pos | null>(() => load(key));
  const start = useRef<{ px: number; py: number; at: Pos; moved: boolean } | null>(null);
  const dragged = useRef(false);
  const [view, setView] = useState(0);

  useEffect(() => {
    const resize = () => setView((v) => v + 1);
    window.addEventListener("resize", resize);
    return () => window.removeEventListener("resize", resize);
  }, []);

  const clamp = useCallback((p: Pos): Pos => {
    const box = ref.current?.getBoundingClientRect();
    const maxX = Math.max(EDGE, window.innerWidth - (box?.width ?? 0) - EDGE);
    const maxY = Math.max(EDGE, window.innerHeight - (box?.height ?? 0) - EDGE);
    return { x: Math.min(Math.max(EDGE, p.x), maxX), y: Math.min(Math.max(EDGE, p.y), maxY) };
  }, []);

  // What is shown is clamped; the saved spot is kept, so closing a panel puts the button back where it was left.
  const [shown, setShown] = useState<Pos | null>(pos);
  useLayoutEffect(() => {
    setShown(pos && clamp(pos));
    const el = ref.current;
    if (!el || !pos || typeof ResizeObserver === "undefined") return;
    const watch = new ResizeObserver(() => setShown(clamp(pos)));
    watch.observe(el);
    return () => watch.disconnect();
  }, [pos, shape, view, clamp]);

  const handle = {
    onPointerDown: (e: ReactPointerEvent<HTMLElement>) => {
      dragged.current = false;
      // buttons inside a header keep working; a button that is itself the handle can be dragged
      const control = (e.target as HTMLElement).closest("button");
      if (e.button !== 0 || (control && control !== e.currentTarget)) return;
      const box = ref.current?.getBoundingClientRect();
      if (!box) return;
      start.current = { px: e.clientX, py: e.clientY, at: { x: box.left, y: window.innerHeight - box.bottom }, moved: false };
      e.currentTarget.setPointerCapture(e.pointerId);
    },
    onPointerMove: (e: ReactPointerEvent<HTMLElement>) => {
      const s = start.current;
      if (!s) return;
      const dx = e.clientX - s.px;
      const dy = e.clientY - s.py;
      if (!s.moved && Math.hypot(dx, dy) < 6) return;
      s.moved = true;
      dragged.current = true;
      setPos(clamp({ x: s.at.x + dx, y: s.at.y - dy }));
    },
    onPointerUp: () => {
      const s = start.current;
      start.current = null;
      if (!s?.moved) return;
      setPos((p) => {
        try {
          if (p) localStorage.setItem(key, JSON.stringify(p));
        } catch {
          /* private window: lasts until reload */
        }
        return p;
      });
    },
    onPointerCancel: () => {
      start.current = null;
    },
  };

  return {
    ref,
    handle,
    style: shown ? { left: shown.x, bottom: shown.y } : undefined,
    moved: pos !== null,
    /** True when the last press turned into a drag, so the click that follows should do nothing. */
    wasDragged: () => dragged.current,
    reset: () => {
      setPos(null);
      try {
        localStorage.removeItem(key);
      } catch {
        /* private window */
      }
    },
  };
}
