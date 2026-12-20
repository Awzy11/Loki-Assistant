/** Reads a training note (markdown) into editable parts and writes edits back into the same lines, so the note
 *  stays exactly as readable in Obsidian. Only table cells, `**Label:** value` lines and the bullet lists under them
 *  change; every other line is kept byte for byte. */

export type Cell = { text: string; edit: boolean };
export type Table = { kind: "table"; start: number; header: string[]; rows: Cell[][]; sepLine: string };
export type Field = { kind: "field"; line: number; label: string; value: string; bullets?: { start: number; end: number; items: string[] } };
export type Text = { kind: "text"; line: number; text: string; style: "h1" | "h2" | "h3" | "em" | "p" | "li" };
export type Part = Table | Field | Text;

const cellsOf = (l: string) => l.trim().replace(/^\|/, "").replace(/\|$/, "").split("|").map((c) => c.trim());
const isSep = (l: string) => /^\|?\s*:?-{2,}:?\s*(\|\s*:?-{2,}:?\s*)*\|?\s*$/.test(l.trim());
const FIELD = /^\*\*([^*]+?):\*\*\s*(.*)$/;

/** Columns a person fills in: anything except the first (row label) column, unless the header says it's a plan value. */
const editableCol = (h: string, i: number) => i > 0 || /^(actual|notes?|done)/i.test(h);

export function parse(md: string): { lines: string[]; parts: Part[]; bodyStart: number } {
  const lines = md.split("\n");
  const parts: Part[] = [];
  let i = 0;
  // skip frontmatter
  let bodyStart = 0;
  if (lines[0] === "---") {
    const end = lines.indexOf("---", 1);
    if (end > 0) bodyStart = i = end + 1;
  }
  while (i < lines.length) {
    const l = lines[i];
    const t = l.trim();
    if (t.startsWith("|") && i + 1 < lines.length && isSep(lines[i + 1])) {
      const header = cellsOf(l);
      const rows: Cell[][] = [];
      let j = i + 2;
      while (j < lines.length && lines[j].trim().startsWith("|")) {
        rows.push(cellsOf(lines[j]).map((c, k) => ({ text: c, edit: editableCol(header[k] ?? "", k) })));
        j++;
      }
      parts.push({ kind: "table", start: i, header, rows, sepLine: lines[i + 1] });
      i = j;
      continue;
    }
    const f = t.match(FIELD);
    if (f) {
      const field: Field = { kind: "field", line: i, label: f[1].trim(), value: f[2].trim() };
      // bullets right under the label (skipping one blank or an italic hint line) belong to it
      let j = i + 1;
      while (j < lines.length && (lines[j].trim() === "" || /^\*\(.*\)\*$/.test(lines[j].trim())) && j < i + 3) j++;
      if (!field.value || /^\*\(.*\)\*$/.test(field.value)) {
        const start = j;
        const items: string[] = [];
        while (j < lines.length && /^\s*-(\s|$)/.test(lines[j])) items.push(lines[j++].replace(/^\s*-\s?/, ""));
        if (items.length) field.bullets = { start, end: j, items };
      }
      parts.push(field);
      i = field.bullets ? field.bullets.end : i + 1;
      continue;
    }
    if (t === "" || t === "---") {
      i++;
      continue;
    }
    const style: Text["style"] = t.startsWith("### ") ? "h3" : t.startsWith("## ") ? "h2" : t.startsWith("# ") ? "h1" : /^\*[^*].*\*$/.test(t) ? "em" : t.startsWith("- ") ? "li" : "p";
    parts.push({ kind: "text", line: i, text: t.replace(/^#+\s*/, "").replace(/^- /, ""), style });
    i++;
  }
  return { lines, parts, bodyStart };
}

const row = (cells: string[]) => `| ${cells.map((c) => c.replace(/\|/g, "/").replace(/\n/g, " ")).join(" | ")} |`;

/** The note with the parts' current values written back into their lines. */
export function serialize(lines: string[], parts: Part[]): string {
  const out = [...lines];
  // apply from the bottom so earlier line numbers stay valid when a bullet list changes length
  const sorted = [...parts].sort((a, b) => (b.kind === "text" ? b.line : b.kind === "table" ? b.start : b.line) - (a.kind === "text" ? a.line : a.kind === "table" ? a.start : a.line));
  for (const p of sorted) {
    if (p.kind === "table") {
      let have = 0;
      while (lines[p.start + 2 + have]?.trim().startsWith("|")) have++;
      p.rows.slice(0, have).forEach((r, k) => {
        const orig = cellsOf(out[p.start + 2 + k]);
        if (r.some((c, n) => c.text !== (orig[n] ?? ""))) out[p.start + 2 + k] = row(r.map((c) => c.text));
      });
    } else if (p.kind === "field") {
      const orig = out[p.line].trim().match(FIELD);
      if (orig && orig[2].trim() !== p.value) out[p.line] = `**${p.label}:**${p.value ? ` ${p.value}` : ""}`;
      const was = p.bullets ? out.slice(p.bullets.start, p.bullets.end).map((l) => l.replace(/^\s*-\s?/, "")) : [];
      if (p.bullets && p.bullets.items.join("\n") !== was.join("\n")) {
        const items = p.bullets.items.filter((x, n, a) => x.trim() || n === a.length - 1);
        out.splice(p.bullets.start, p.bullets.end - p.bullets.start, ...(items.length ? items : [""]).map((x) => `- ${x}`));
      }
    }
  }
  return out.join("\n");
}

/** `[[Link]]` / `[[Link|label]]` / `**bold**` reduced to plain words for display. */
export const plainMd = (s: string) => s.replace(/\[\[([^\]|]+)\|?([^\]]*)\]\]/g, (_, a, b) => b || a).replace(/\*\*([^*]+)\*\*/g, "$1").replace(/(^|\s)\*([^*]+)\*(?=\s|$|[.,;:])/g, "$1$2");

/** A frontmatter scalar (`key: value`), or "" when absent. */
export function fmGet(md: string, key: string): string {
  const m = md.match(/^---\n([\s\S]*?)\n---/);
  const l = m?.[1].split("\n").find((x) => x.startsWith(`${key}:`));
  return l ? l.slice(key.length + 1).trim() : "";
}

/** The note with frontmatter scalars set (empty value removes the key). Adds frontmatter if missing. */
export function fmSet(md: string, vals: Record<string, string>): string {
  const m = md.match(/^---\n([\s\S]*?)\n---/);
  let fm = m ? m[1].split("\n") : [];
  for (const [k, v] of Object.entries(vals)) {
    const i = fm.findIndex((x) => x.startsWith(`${k}:`));
    if (!v.trim()) { if (i >= 0) fm.splice(i, 1); continue; }
    if (i >= 0) fm[i] = `${k}: ${v.trim()}`;
    else fm.push(`${k}: ${v.trim()}`);
  }
  fm = fm.filter((x, i) => x.trim() || i < fm.length - 1);
  const head = `---\n${fm.join("\n")}\n---`;
  return m ? md.replace(/^---\n[\s\S]*?\n---/, head) : `${head}\n\n${md}`;
}

/** The PR note with a new row placed above that lift's existing rows (newest first), or at the table's end. */
export function addPrRow(md: string, cells: string[]): string {
  const ls = md.split("\n");
  const h = ls.findIndex((l) => /^\|\s*Lift/i.test(l.trim()));
  if (h < 0) return md;
  let end = h + 2;
  while (ls[end]?.trim().startsWith("|")) end++;
  const key = cells[0].trim().toLowerCase();
  let at = end;
  for (let i = h + 2; i < end; i++) if (cellsOf(ls[i])[0]?.toLowerCase() === key) { at = i; break; }
  ls.splice(at, 0, row(cells));
  return ls.join("\n");
}

export function prLifts(md: string): string[] {
  const ls = md.split("\n");
  const h = ls.findIndex((l) => /^\|\s*Lift/i.test(l.trim()));
  if (h < 0) return [];
  const out: string[] = [];
  for (let i = h + 2; ls[i]?.trim().startsWith("|"); i++) { const c = cellsOf(ls[i])[0]; if (c && !out.includes(c)) out.push(c); }
  return out;
}
