import { useState } from "react";

export type Quad = { key: string; name: string; hint: string; tone: string };
export type Chip = { id: string; label: string; at: string; suggested?: boolean; flag?: boolean };

/** A two-by-two matrix. Tap an item and then a square (or drag it there); tap a placed item again to move it. */
export default function Matrix({ title, columns, rows, quads, chips, onPlace }: {
  title: string; columns: [string, string]; rows: [string, string];
  /** top-left, top-right, bottom-left, bottom-right */
  quads: [Quad, Quad, Quad, Quad]; chips: Chip[]; onPlace: (id: string, quad: string) => void;
}) {
  const [picked, setPicked] = useState<string | null>(null);
  const place = (id: string | null, q: string) => { if (id) { onPlace(id, q); setPicked(null); } };
  const chip = (c: Chip) => (
    <button type="button" key={c.id} draggable aria-pressed={picked === c.id} title={c.label}
      className={`mx2-chip ${picked === c.id ? "on" : ""} ${c.suggested ? "sug" : ""} ${c.flag ? "flag" : ""}`}
      onDragStart={(e) => { e.dataTransfer.setData("text/plain", c.id); setPicked(c.id); }}
      onClick={(e) => { e.stopPropagation(); setPicked(picked === c.id ? null : c.id); }}>{c.label}</button>
  );
  const drop = (q: string) => ({
    onDragOver: (e: React.DragEvent) => e.preventDefault(),
    onDrop: (e: React.DragEvent) => { e.preventDefault(); place(e.dataTransfer.getData("text/plain") || picked, q); },
    onClick: () => place(picked, q),
  });
  const loose = chips.filter((c) => !quads.some((q) => q.key === c.at));
  const cell = (q: Quad) => (
    <div className={`mx2-cell mx2-${q.tone} ${picked ? "aim" : ""}`} {...drop(q.key)}>
      <button type="button" className="mx2-name" disabled={!picked} aria-label={`Place in ${q.name}`} onClick={(e) => { e.stopPropagation(); place(picked, q.key); }}><b>{q.name}</b> <small>{chips.filter((c) => c.at === q.key).length}</small></button>
      <small className="mx2-hint">{q.hint}</small>
      <div className="mx2-chips">{chips.filter((c) => c.at === q.key).map(chip)}</div>
    </div>
  );
  return (
    <section className="mx-card">
      <h3>{title}</h3>
      <div className="mx2">
        <span />
        <span className="mx2-col">{columns[0]}</span><span className="mx2-col">{columns[1]}</span>
        <span className="mx2-row">{rows[0]}</span>{cell(quads[0])}{cell(quads[1])}
        <span className="mx2-row">{rows[1]}</span>{cell(quads[2])}{cell(quads[3])}
      </div>
      <div className="mx2-tray" {...drop("")}>
        <small className="mx-meta">{loose.length ? `Not placed (${loose.length}): tap one, then a square.` : "Everything is placed."}</small>
        <div className="mx2-chips">{loose.map(chip)}</div>
      </div>
    </section>
  );
}

export const EISENHOWER: [Quad, Quad, Quad, Quad] = [
  { key: "Q1", name: "Q1 Do", hint: "Crisis, deadline, formation", tone: "bad" },
  { key: "Q2", name: "Q2 Schedule", hint: "Deep work, projects, relationships, health", tone: "good" },
  { key: "Q3", name: "Q3 Delegate", hint: "Delegate, automate or drop", tone: "warn" },
  { key: "Q4", name: "Q4 Delete", hint: "Busywork. Delete without guilt", tone: "dim" },
];
export const GAIN: [Quad, Quad, Quad, Quad] = [
  { key: "G", name: "G Give to AI", hint: "Repetitive, rules-based, returns time", tone: "good" },
  { key: "N", name: "N No AI", hint: "Leadership, presence, relationships", tone: "bad" },
  { key: "A", name: "A Accelerate", hint: "Research and analysis: AI does most", tone: "warn" },
  { key: "I", name: "I Integrate", hint: "Taste and judgment: you direct", tone: "dim" },
];
