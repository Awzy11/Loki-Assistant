import { useState } from "react";
import { useSend, SentNote } from "./GenPlan";

/** A form the assistant asks the user to fill in, in place of a numbered list of questions.
 * Answers go back as one message, labelled, so the assistant can map them to its questions. */
export interface FormField {
  label: string;
  kind?: "text" | "long" | "scale" | "choice" | "multi";
  hint?: string;
  options?: string[];
  value?: string;
  min?: number;
  max?: number;
}
export interface FormSpec {
  type: "form";
  title?: string;
  prompt?: string;
  fields: FormField[];
  submit?: string;
}

export function validForm(o: Record<string, unknown>): string | null {
  const f = o.fields;
  if (!Array.isArray(f) || f.length === 0) return "form.fields must be a non-empty list";
  for (const x of f) {
    if (!x || typeof x.label !== "string") return "form.fields must each have a label";
    if ((x.kind === "choice" || x.kind === "multi") && (!Array.isArray(x.options) || !x.options.every((s: unknown) => typeof s === "string")))
      return `form field "${x.label}" needs options (list of strings)`;
  }
  return null;
}

export function UiForm({ spec }: { spec: FormSpec }) {
  const s = useSend();
  const [vals, setVals] = useState<string[]>(() => spec.fields.map((f) => f.value ?? ""));
  const set = (i: number, v: string) => setVals((p) => p.map((x, j) => (j === i ? v : x)));
  const filled = vals.filter((v) => v.trim()).length;
  const locked = !s.can || !!s.sent;
  const submit = () => {
    const lines = spec.fields.map((f, i) => {
      const v = vals[i].trim();
      if (!v) return `**${f.label}:** (skipped)`;
      return v.includes("\n") ? `**${f.label}:**\n${v}` : `**${f.label}:** ${v}`;
    });
    s.send(`Form — ${spec.title ?? "answers"}\n\n${lines.join("\n\n")}`, `${filled} of ${spec.fields.length} answered`);
  };
  return (
    <form
      className="loki-form"
      onSubmit={(e) => {
        e.preventDefault();
        submit();
      }}
    >
      {spec.prompt && <div className="loki-ui-prompt">{spec.prompt}</div>}
      {spec.fields.map((f, i) => {
        const id = `lf-${i}`;
        const kind = f.kind ?? "text";
        let input;
        if (kind === "long") {
          input = <textarea id={id} rows={3} value={vals[i]} disabled={locked} onChange={(e) => set(i, e.target.value)} />;
        } else if (kind === "scale") {
          const lo = f.min ?? 1, hi = f.max ?? 5;
          const nums = Array.from({ length: Math.max(1, Math.min(11, hi - lo + 1)) }, (_, k) => String(lo + k));
          input = (
            <div className="loki-form-pills" role="radiogroup" aria-labelledby={`${id}-l`}>
              {nums.map((n) => (
                <button key={n} type="button" role="radio" aria-checked={vals[i] === n} className={vals[i] === n ? "on" : ""} disabled={locked}
                  onClick={() => set(i, vals[i] === n ? "" : n)}>{n}</button>
              ))}
            </div>
          );
        } else if (kind === "choice" || kind === "multi") {
          const picked = kind === "multi" ? vals[i].split(", ").filter(Boolean) : [vals[i]];
          input = (
            <div className="loki-form-pills" aria-labelledby={`${id}-l`}>
              {(f.options ?? []).map((o) => {
                const on = picked.includes(o);
                return (
                  <button key={o} type="button" aria-pressed={on} className={on ? "on" : ""} disabled={locked}
                    onClick={() => {
                      if (kind === "choice") set(i, on ? "" : o);
                      else set(i, (f.options ?? []).filter((x) => (x === o ? !on : picked.includes(x))).join(", "));
                    }}>{o}</button>
                );
              })}
            </div>
          );
        } else {
          input = <input id={id} type="text" value={vals[i]} disabled={locked} onChange={(e) => set(i, e.target.value)} />;
        }
        return (
          <div className="loki-form-field" key={i}>
            <label id={`${id}-l`} htmlFor={id}>{f.label}</label>
            {f.hint && <div className="loki-form-hint">{f.hint}</div>}
            {input}
          </div>
        );
      })}
      <div className="loki-ui-actions">
        <span className="loki-ui-note">{filled} of {spec.fields.length} answered · blanks are fine</span>
        <button type="submit" className="loki-ui-primary" disabled={locked || filled === 0}>{spec.submit ?? "Send answers"}</button>
      </div>
      <SentNote sent={s.sent} can={s.can} />
    </form>
  );
}
