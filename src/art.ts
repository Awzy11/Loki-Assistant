/**
 * Procedural "album art" for dashboard cards: layered paper-cut waves, a glowing orb, flowing
 * ribbons and drifting petals, drawn as an SVG from a seeded random generator so the same card
 * always gets the same picture. Original artwork (no images are stored or fetched).
 */

type Palette = { bg: [string, string]; deep: string; mid: string; light: string; accent: string; warm: string; cream: string };

const PALETTES: Record<string, Palette> = {
  task: { bg: ["#0c2225", "#143b3a"], deep: "#12373a", mid: "#2a6f69", light: "#5fa596", accent: "#e8875a", warm: "#f0b27a", cream: "#f6d9b8" },
  event: { bg: ["#170f22", "#2c1740"], deep: "#2a1740", mid: "#5b3084", light: "#b0517a", accent: "#f08a5d", warm: "#f6b87a", cream: "#fbe0b8" },
  sprint: { bg: ["#0a1a2c", "#12304c"], deep: "#12304c", mid: "#2a6290", light: "#5fa3b8", accent: "#e7b56d", warm: "#efcf8e", cream: "#f7e8c4" },
  shape: { bg: ["#0b2229", "#103a44"], deep: "#0f3b47", mid: "#2b7d86", light: "#6fb8b4", accent: "#f2a65a", warm: "#f6c987", cream: "#fbe7c4" },
  week: { bg: ["#121a33", "#1f2d57"], deep: "#1d2c5a", mid: "#4256a8", light: "#7f8fd6", accent: "#f08fa0", warm: "#f5b9a8", cream: "#fbe1d6" },
  news: { bg: ["#15181d", "#26303b"], deep: "#252f3b", mid: "#4d6478", light: "#8aa3b5", accent: "#e2a24a", warm: "#efc784", cream: "#f6e4c0" },
  signals: { bg: ["#220f14", "#3b1a22"], deep: "#3a1a21", mid: "#8a3a3f", light: "#c9695a", accent: "#f0a35c", warm: "#f5c58a", cream: "#fbe3c4" },
  leads: { bg: ["#1c1309", "#34240f"], deep: "#33240f", mid: "#8a5a22", light: "#c9944a", accent: "#4fb39a", warm: "#f0cd7a", cream: "#f8ecc4" },
  loki: { bg: ["#0b1f16", "#13402b"], deep: "#12402b", mid: "#2b7a4b", light: "#5fb27a", accent: "#e3b94f", warm: "#efcf6a", cream: "#f7ecb8" },
};

function hash(str: string): number {
  let h = 1779033703 ^ str.length;
  for (let i = 0; i < str.length; i++) {
    h = Math.imul(h ^ str.charCodeAt(i), 3432918353);
    h = (h << 13) | (h >>> 19);
  }
  return (h ^ (h >>> 16)) >>> 0;
}

function rng(seed: string) {
  let a = hash(seed);
  return () => {
    a |= 0;
    a = (a + 0x6d2b79f5) | 0;
    let t = Math.imul(a ^ (a >>> 15), 1 | a);
    t = (t + Math.imul(t ^ (t >>> 7), 61 | t)) ^ t;
    return ((t ^ (t >>> 14)) >>> 0) / 4294967296;
  };
}

const W = 1200;
const H = 640;

function wave(r: () => number, base: number, amp: number, fill: string, opacity: number): string {
  const steps = 5;
  let d = `M -60 ${H + 20} L -60 ${base}`;
  let x = -60;
  const dx = (W + 120) / steps;
  for (let i = 0; i < steps; i++) {
    const y1 = base - amp * (0.4 + r());
    const y2 = base + amp * (r() - 0.6);
    const yEnd = base + amp * (r() - 0.5);
    d += ` C ${(x + dx * 0.35).toFixed(0)} ${y1.toFixed(0)}, ${(x + dx * 0.65).toFixed(0)} ${y2.toFixed(0)}, ${(x + dx).toFixed(0)} ${yEnd.toFixed(0)}`;
    x += dx;
  }
  d += ` L ${W + 60} ${H + 20} Z`;
  return `<path d="${d}" fill="${fill}" fill-opacity="${opacity}"/>`;
}

function ribbon(r: () => number, p: Palette, widthScale: number): string {
  const x0 = -40 + r() * 200;
  const y0 = H * (0.7 + r() * 0.3);
  const c1x = W * (0.2 + r() * 0.3), c1y = H * (r() * 0.5);
  const c2x = W * (0.5 + r() * 0.3), c2y = H * (0.5 + r() * 0.6);
  const x1 = W * (0.75 + r() * 0.3), y1 = H * (r() * 0.6);
  const d = `M ${x0.toFixed(0)} ${y0.toFixed(0)} C ${c1x.toFixed(0)} ${c1y.toFixed(0)}, ${c2x.toFixed(0)} ${c2y.toFixed(0)}, ${x1.toFixed(0)} ${y1.toFixed(0)}`;
  const colors = [p.cream, p.warm, p.accent, p.light];
  const w = (16 + r() * 28) * widthScale;
  let out = "";
  for (let i = 0; i < 4; i++) {
    out += `<path d="${d}" fill="none" stroke="${colors[(i + Math.floor(r() * 4)) % 4]}" stroke-opacity="${(0.55 + r() * 0.35).toFixed(2)}" stroke-width="${(w * (1 - i * 0.22)).toFixed(1)}" stroke-linecap="round" transform="translate(${(i * 7).toFixed(0)} ${(i * 9).toFixed(0)})"/>`;
  }
  return out;
}

function petal(r: () => number, p: Palette, cx: number, cy: number, size: number): string {
  const colors = [p.cream, p.warm, p.accent, p.light, p.mid];
  const fill = colors[Math.floor(r() * colors.length)];
  const rot = (r() * 360).toFixed(0);
  // teardrop: pointed at the top, round at the bottom
  const s = size;
  return `<path d="M 0 ${-s} C ${s * 0.9} ${-s * 0.2}, ${s * 0.7} ${s * 0.9}, 0 ${s * 0.9} C ${-s * 0.7} ${s * 0.9}, ${-s * 0.9} ${-s * 0.2}, 0 ${-s} Z" fill="${fill}" fill-opacity="${(0.75 + r() * 0.25).toFixed(2)}" transform="translate(${cx.toFixed(0)} ${cy.toFixed(0)}) rotate(${rot})"/>`;
}

export function artSvg(seed: string, kind: string): string {
  const p = PALETTES[kind] ?? PALETTES.task;
  const r = rng(`${kind}:${seed}`);
  const orbX = W * (0.55 + r() * 0.3);
  const orbY = H * (0.2 + r() * 0.2);
  const orbR = 70 + r() * 70;
  let body = "";
  // far hills, then nearer ones, each darker
  body += wave(r, H * 0.52, 90, p.light, 0.55);
  body += `<circle cx="${orbX.toFixed(0)}" cy="${orbY.toFixed(0)}" r="${(orbR * 1.9).toFixed(0)}" fill="url(#glow)"/>`;
  body += `<circle cx="${orbX.toFixed(0)}" cy="${orbY.toFixed(0)}" r="${orbR.toFixed(0)}" fill="url(#orb)"/>`;
  body += wave(r, H * 0.62, 80, p.mid, 0.85);
  body += ribbon(r, p, 1);
  body += wave(r, H * 0.74, 70, p.deep, 0.95);
  body += ribbon(r, p, 0.7);
  body += wave(r, H * 0.86, 50, p.bg[0], 1);
  // petals along a diagonal sweep
  const n = 16 + Math.floor(r() * 8);
  for (let i = 0; i < n; i++) {
    const t = i / (n - 1);
    const x = W * (0.2 + t * 0.75) + (r() - 0.5) * 160;
    const y = H * (0.85 - t * 0.65 + Math.sin(t * 6) * 0.08) + (r() - 0.5) * 120;
    body += petal(r, p, x, y, 8 + r() * 26);
  }
  for (let i = 0; i < 6; i++) body += `<circle cx="${(W * (0.3 + r() * 0.65)).toFixed(0)}" cy="${(H * (0.15 + r() * 0.6)).toFixed(0)}" r="${(4 + r() * 8).toFixed(1)}" fill="${p.cream}" fill-opacity="0.85"/>`;
  return `<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 ${W} ${H}" preserveAspectRatio="xMidYMid slice">
<defs>
<linearGradient id="bg" x1="0" y1="0" x2="1" y2="1"><stop offset="0" stop-color="${p.bg[0]}"/><stop offset="1" stop-color="${p.bg[1]}"/></linearGradient>
<radialGradient id="orb"><stop offset="0" stop-color="${p.cream}"/><stop offset="0.7" stop-color="${p.warm}"/><stop offset="1" stop-color="${p.accent}"/></radialGradient>
<radialGradient id="glow"><stop offset="0" stop-color="${p.warm}" stop-opacity="0.55"/><stop offset="1" stop-color="${p.warm}" stop-opacity="0"/></radialGradient>
<filter id="grain"><feTurbulence type="fractalNoise" baseFrequency="0.85" numOctaves="2" seed="${hash(seed) % 100}"/><feColorMatrix values="0 0 0 0 1  0 0 0 0 1  0 0 0 0 1  0 0 0 0.07 0"/></filter>
</defs>
<rect width="${W}" height="${H}" fill="url(#bg)"/>
${body}
<rect width="${W}" height="${H}" filter="url(#grain)"/>
</svg>`;
}

/** A CSS `url(...)` for use as a background image. */
export function artUrl(seed: string, kind: string): string {
  return `url("data:image/svg+xml;utf8,${encodeURIComponent(artSvg(seed, kind))}")`;
}
