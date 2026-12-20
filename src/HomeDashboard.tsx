import { useState } from "react";
import { artUrl } from "./art";
import RecordingsCard from "./features/voice/RecordingsCard";
import { plain } from "./plainTitle";
import { navigate, slugOf } from "./router";
import { quietDays } from "./dashboards";
import { decideNeedsYou, markTask, type Briefing, type BriefingRow, type BriefingSeries, type NeedsYou } from "./transport";

/** Home: a header band, today's timeline, what needs you, what's coming, the week, rhythm trends, then small glance tiles. */

const find = (data: NeedsYou | null, kind: string) => data?.briefings?.find((b) => b.kind === kind);
const rowsOf = (b?: Briefing) => (b?.rows ?? []).filter((r) => !r.heading && (r.head || r.text));
const greeting = (h: number) => (h < 5 ? "Good night" : h < 12 ? "Good morning" : h < 17 ? "Good afternoon" : "Good evening");
const toMin = (hhmm: string) => {
  const m = hhmm.match(/^(\d{2})(\d{2})/);
  return m ? +m[1] * 60 + +m[2] : null;
};

function weatherIcon(text: string) {
  const t = text.toLowerCase();
  if (/thunder/.test(t)) return "⛈";
  if (/snow|sleet/.test(t)) return "❄";
  if (/rain|drizzle|shower/.test(t)) return "🌧";
  if (/overcast|cloud/.test(t)) return "☁";
  if (/fog|mist/.test(t)) return "🌫";
  return "☀";
}

function Spark({ s }: { s: BriefingSeries }) {
  const pts = s.points.map((v, i) => [i, v] as const).filter((p): p is readonly [number, number] => p[1] !== null);
  if (pts.length < 2) return null;
  const ys = pts.map((p) => p[1]);
  const lo = Math.min(...ys), hi = Math.max(...ys), span = hi - lo || 1, n = s.points.length - 1 || 1;
  const d = pts.map(([i, v], k) => `${k ? "L" : "M"}${(i / n) * 100},${28 - ((v - lo) / span) * 24}`).join(" ");
  const last = pts[pts.length - 1][1];
  return (
    <div className="hd-spark">
      <span className="hd-spark-name">{s.name}</span>
      <svg viewBox="0 -2 100 32" preserveAspectRatio="none" aria-hidden="true"><path d={d} /></svg>
      <b>{Number.isInteger(last) ? last : last.toFixed(1)}{s.unit ? ` ${s.unit}` : ""}</b>
    </div>
  );
}

function WeatherChart({ rows }: { rows: BriefingRow[] }) {
  const pts = rows.map((r) => ({ h: r.head ?? "", t: Number(r.text.match(/(-?\d+)°/)?.[1] ?? NaN), rain: Number(r.text.match(/(\d+)% rain/)?.[1] ?? 0), icon: weatherIcon(r.text) })).filter((p) => !Number.isNaN(p.t));
  if (pts.length < 2) return null;
  const lo = Math.min(...pts.map((p) => p.t)) - 2, hi = Math.max(...pts.map((p) => p.t)) + 2, W = 300, H = 90;
  const x = (i: number) => 18 + (i / (pts.length - 1)) * (W - 36);
  const y = (t: number) => 14 + (1 - (t - lo) / (hi - lo || 1)) * 46;
  const line = pts.map((p, i) => `${i ? "L" : "M"}${x(i)},${y(p.t)}`).join(" ");
  return (
    <svg className="hd-wxchart" viewBox={`0 0 ${W} ${H + 34}`} role="img" aria-label={pts.map((p) => `${p.h} ${p.t}°`).join(", ")}>
      <defs><linearGradient id="hdwx" x1="0" y1="0" x2="0" y2="1"><stop offset="0" stopColor="var(--accent)" stopOpacity="0.35" /><stop offset="1" stopColor="var(--accent)" stopOpacity="0" /></linearGradient></defs>
      <path d={`${line} L${x(pts.length - 1)},${H - 18} L${x(0)},${H - 18} Z`} fill="url(#hdwx)" />
      <path d={line} fill="none" stroke="var(--accent)" strokeWidth="2.5" strokeLinejoin="round" />
      {pts.map((p, i) => (
        <g key={i}>
          <circle cx={x(i)} cy={y(p.t)} r="3.5" fill="var(--accent-hi)" />
          <text x={x(i)} y={y(p.t) - 8} textAnchor="middle" className="hd-wx-t">{p.t}°</text>
          <text x={x(i)} y={H + 18} textAnchor="middle" className="hd-wx-ico">{p.icon}</text>
          <text x={x(i)} y={H + 32} textAnchor="middle" className="hd-wx-h">{p.h} · {p.rain}%</text>
        </g>
      ))}
    </svg>
  );
}

function Card({ title, more, className = "", children }: { title: string; more?: string; className?: string; children: React.ReactNode }) {
  return (
    <section className={`hd-card ${className}`}>
      <header>
        <h3>{title}</h3>
        {more && <button type="button" className="hd-more" onClick={() => navigate(more)}>Open ›</button>}
      </header>
      {children}
    </section>
  );
}

export default function HomeDashboard({ data, now, onAsk, refresh }: { data: NeedsYou | null; now: Date; onAsk: (prompt: string) => void; refresh: () => void }) {
  const shape = find(data, "shape"), week = find(data, "week"), weather = find(data, "weather"), countdowns = find(data, "countdowns");
  const rhythm = find(data, "rhythm"), news = find(data, "news"), signals = find(data, "signals"), finance = find(data, "finance");
  const network = find(data, "network"), saved = find(data, "saved"), mail = find(data, "mail"), training = find(data, "training");
  type Sec = { name: string; done: number; total: number; items: { done: boolean; text: string }[] };
  const sections = ((shape?.data as { sections?: Sec[] } | undefined)?.sections ?? []).filter((x) => x.total > 0);
  const [ticked, setTicked] = useState<Record<string, boolean>>({});
  const isDone = (sec: string, t: { done: boolean; text: string }) => ticked[`${sec}|${t.text}`] ?? t.done;
  const toggle = (sec: string, t: { done: boolean; text: string }) => {
    const k = `${sec}|${t.text}`, next = !isDone(sec, t);
    setTicked((m) => ({ ...m, [k]: next }));
    if (!shape?.source_path) return;
    void markTask(shape.source_path, t.text, sec, next, "")
      .then(refresh)
      .catch(() => setTicked((m) => ({ ...m, [k]: !next })));
  };
  const taskTotal = sections.reduce((n, x) => n + x.total, 0), taskDone = sections.reduce((n, x) => n + x.done, 0);
  const mailAction = (mail?.rows ?? []).filter((r) => r.status === "warn");
  const tWeek = ((training?.data as { week?: { date: string; type: string; logged: boolean }[] } | undefined)?.week ?? []);
  const rhythmRows = rowsOf(rhythm);
  const nowRow = rowsOf(weather).find((r) => r.head === "Now");
  const todayRow = rowsOf(weather).find((r) => r.head === "Today");
  const temp = nowRow?.text.match(/-?\d+°/)?.[0];
  const cond = nowRow?.text.split("·")[1]?.trim();
  const nowMin = now.getHours() * 60 + now.getMinutes();
  const blocks = rowsOf(shape).filter((r) => /^\d{4}/.test(r.head ?? ""));
  const routines = ((shape?.data as { routines?: { cmd: string; done: boolean; text: string }[] } | undefined)?.routines ?? []);
  const active = ((week?.data as { active?: { done: boolean; text: string }[] } | undefined)?.active ?? []);
  const doneCount = active.filter((a) => a.done).length;
  const goal = rowsOf(week).find((r) => r.head === "Goal")?.text;
  const capacity = rowsOf(week).find((r) => r.head === "Capacity")?.text;
  const coming = rowsOf(countdowns).slice(0, 5);
  type BL = { name: string; area: string; next_action: string; sprint: string; mtime?: number };
  const blItems = ((find(data, "backlog")?.data as { items?: BL[] } | undefined)?.items ?? []);
  const blActive = blItems.filter((i) => i.sprint === "active");
  const blShow = blActive.length ? blActive : blItems.filter((i) => i.next_action && quietDays(i) < 30).sort((x, y) => (y.mtime ?? 0) - (x.mtime ?? 0));
  const blQuiet = blItems.filter((i) => i.sprint !== "active" && quietDays(i) >= 30).length;
  const items = data?.items ?? [];
  const next = coming[0];
  const hourly = rowsOf(weather).filter((r) => /\d\s?(am|pm)/i.test(r.head ?? ""));
  const inbox = rowsOf(saved).find((r) => r.head === "Inbox")?.text;
  const quiet = network && /quiet|ok/i.test(network.pill);
  const done = (id: string) => {
    const it = items.find((i) => i.id === id);
    if (it) void decideNeedsYou(it, "done").then(refresh).catch(() => {});
  };

  return (
    <div className="hd">
      <section className="hd-hero" style={{ backgroundImage: artUrl(data?.date ?? "today", "shape", "today") }}>
        <div className="hd-hero-shade" />
        <div className="hd-hero-main">
          <h1>{greeting(now.getHours())}</h1>
          <p className="hd-hero-date">{now.toLocaleDateString([], { weekday: "long", month: "long", day: "numeric" })}</p>
          <p className="hd-hero-line">
            {items.length > 0 ? <><b>{items.length}</b> need you</> : "Nothing needs you"}
            {next && <> · next: {plain(next.text).replace(/^\d{4}–\d{4} — /, "")} <small>({next.head?.split(" · ")[0]})</small></>}
          </p>
        </div>
        {temp && (
          <button type="button" className="hd-hero-weather" onClick={() => navigate(`/b/${slugOf("weather")}`)}>
            <span className="hd-wx-icon" aria-hidden="true">{weatherIcon(cond ?? "")}</span>
            <span className="hd-wx-temp">{temp}</span>
            <span className="hd-wx-cond">{cond}{todayRow ? ` · ${todayRow.text.split("·")[0].replace("high ", "H ").replace(" / low ", " L ")}` : ""}</span>
          </button>
        )}
      </section>

      <div className="hd-grid">
        <RecordingsCard onAsk={onAsk} />
        <Card title={`Today's tasks${taskTotal ? ` · ${taskDone}/${taskTotal}` : ""}`} more={data ? `/day/${data.date}` : undefined} className="hd-tasks">
          {sections.length ? (
            sections.map((sec) => (
              <div className="hd-taskgroup" key={sec.name}>
                <h4>{sec.name}</h4>
                <ul className="hd-list">
                  {sec.items.filter((t) => !t.done).map((t, i) => (
                    <li key={i} className={isDone(sec.name, t) ? "done" : ""}><button type="button" role="checkbox" aria-checked={isDone(sec.name, t)} aria-label={plain(t.text)} className={`hd-box ${isDone(sec.name, t) ? "on" : ""}`} onClick={() => toggle(sec.name, t)} /><span>{plain(t.text)}</span></li>
                  ))}
                </ul>
                {sec.done > 0 && (
                  <details className="hd-done">
                    <summary>✓ {sec.done} done</summary>
                    <ul className="hd-list">
                      {sec.items.filter((t) => t.done).map((t, i) => (
                        <li key={i} className={isDone(sec.name, t) ? "done" : ""}><button type="button" role="checkbox" aria-checked={isDone(sec.name, t)} aria-label={plain(t.text)} title="Reopen" className={`hd-box ${isDone(sec.name, t) ? "on" : ""}`} onClick={() => toggle(sec.name, t)} /><span>{plain(t.text)}</span></li>
                      ))}
                    </ul>
                  </details>
                )}
              </div>
            ))
          ) : (
            <p className="hd-empty">No tasks in today's note.</p>
          )}
          {blocks.length > 0 && (
            <details className="hd-blocks">
              <summary>Time blocks ({blocks.length})</summary>
              <ol className="hd-timeline">
                {blocks.map((r: BriefingRow, i) => {
                  const [a, b] = (r.head ?? "").split("–");
                  const st = toMin(a), en = toMin(b ?? "");
                  const state = st !== null && en !== null ? (nowMin >= en ? "past" : nowMin >= st ? "now" : "") : "";
                  return <li key={i} className={state}><time>{a}</time><span>{r.text}</span></li>;
                })}
              </ol>
            </details>
          )}
          {routines.length > 0 && (
            <div className="hd-chips">
              {routines.map((r) => (
                <button type="button" key={r.cmd} className={r.done ? "done" : ""} onClick={() => onAsk(r.cmd)} title={r.text}>{r.done ? "✓ " : ""}{r.cmd}</button>
              ))}
            </div>
          )}
        </Card>

        <Card title="Weather" more={weather ? `/b/${slugOf("weather")}` : undefined} className="hd-weather">
          {hourly.length >= 2 ? <WeatherChart rows={hourly} /> : <p className="hd-empty">No forecast.</p>}
          {todayRow && <p className="hd-dim">{todayRow.text}</p>}
        </Card>

        <Card title={`Needs you${items.length ? ` · ${items.length}` : ""}`} more="/needs" className="hd-needs">
          {items.length ? (
            <ul className="hd-list">
              {items.slice(0, 4).map((it) => (
                <li key={it.id}>
                  <button type="button" className="hd-check" aria-label={`Done: ${plain(it.title)}`} title="Done" onClick={() => done(it.id)} />
                  <span>{plain(it.title)}{it.when && <small>{it.when}</small>}</span>
                </li>
              ))}
            </ul>
          ) : (
            <p className="hd-empty">All clear.</p>
          )}
        </Card>

        <Card title="Email" more={mail ? `/b/${slugOf("mail")}` : undefined} className="hd-mail">
          {mail ? (
            <>
              <p className="hd-big"><b>{mail.blurb.match(/(\d+) need action/)?.[1] ?? mailAction.length}</b> need action <small>· {mail.blurb.match(/(\d+) unread/)?.[1] ?? "?"} unread · {mail.pill}</small></p>
              <ul className="hd-mails">
                {mailAction.slice(0, 4).map((r, i) => (
                  <li key={i}><b>{r.head}</b><span>{r.text.replace(/ · \d+ (d|h|min) ago$/, "")}</span></li>
                ))}
              </ul>
            </>
          ) : (
            <p className="hd-empty">Email isn't connected on this Loki.</p>
          )}
        </Card>

        <Card title="Fitness & energy" more={training ? `/b/${slugOf("training")}` : rhythm ? `/b/${slugOf("rhythm")}` : undefined} className="hd-fit">
          {tWeek.length > 0 && (
            <div className="hd-week">
              {tWeek.map((t) => (
                <span key={t.date} className={t.logged ? "logged" : ""} title={`${t.date} · ${t.type}${t.logged ? " · logged" : ""}`}>
                  <small>{new Date(`${t.date}T12:00`).toLocaleDateString([], { weekday: "narrow" })}</small>
                  <i />
                  <em>{t.type}</em>
                </span>
              ))}
            </div>
          )}
          {training && <p className="hd-dim">{training.blurb}</p>}
          {rhythm && <div className="hd-sparks">{rhythm.series.filter((x) => x.name !== "Waist").map((x) => <Spark key={x.name} s={x} />)}</div>}
          {rhythmRows.filter((r) => /Starting state|Depletion/.test(r.head ?? "")).map((r) => (
            <p className="hd-dim" key={r.head}><b>{r.head}</b> {r.text}</p>
          ))}
        </Card>

        <Card title="News" more={news ? `/b/${slugOf("news")}` : undefined} className="hd-news">
          {news ? (
            <ul className="hd-newslist">
              {rowsOf(news).slice(0, 5).map((r, i) => (
                <li key={i}><span className="hd-tag">{r.head}</span><span>{r.text}</span></li>
              ))}
            </ul>
          ) : (
            <p className="hd-empty">No digest today.</p>
          )}
        </Card>
      </div>

      <div className="hd-grid hd-second">
        <Card title="Coming up" more={countdowns ? `/b/${slugOf("countdowns")}` : undefined}>
          <ul className="hd-coming">
            {coming.map((r, i) => {
              const when = r.head?.split(" · ")[0] ?? "";
              const days = when === "today" ? "0" : when === "tomorrow" ? "1" : when.match(/\d+/)?.[0] ?? "·";
              return (
                <li key={i}>
                  <span className="hd-days"><b>{days}</b><small>{days === "1" ? "day" : "days"}</small></span>
                  <span>{plain(r.text)}</span>
                </li>
              );
            })}
            {!coming.length && <li className="hd-empty">Nothing dated ahead.</li>}
          </ul>
        </Card>
        <Card title={week?.title ?? "This week"} more={week ? `/b/${slugOf("week")}` : undefined}>
          {goal && <p className="hd-goal">{goal}</p>}
          {active.length > 0 && (
            <div className="hd-progress" aria-label={`${doneCount} of ${active.length} done`}>
              <div><span style={{ width: `${(doneCount / active.length) * 100}%` }} /></div>
              <small>{doneCount} of {active.length} sprint items done</small>
            </div>
          )}
          {capacity && <p className="hd-dim">{capacity}</p>}

        </Card>
        {blItems.length > 0 && (
          <Card title={blActive.length ? `Backlog · ${blActive.length} active` : "Backlog · ready to start"} more={`/b/${slugOf("backlog")}`} className="hd-backlog">
            <ul className="hd-bl">
              {blShow.slice(0, 5).map((i) => (
                <li key={i.name}>
                  <b>{i.name}</b>
                  <span>{i.next_action ? <>Start: {i.next_action}</> : <em>No next action yet</em>}</span>
                </li>
              ))}
              {!blShow.length && <li className="hd-empty">Nothing ready.</li>}
            </ul>
            <p className="hd-dim">{blActive.length} active · {blItems.filter((i) => i.sprint === "queue").length} queued · {blItems.length} in all{blQuiet ? ` · ${blQuiet} untouched 30+ days` : ""}</p>
          </Card>
        )}
      </div>

      <div className="hd-glance">
        {false && signals && ( /* Markets tile archived 2026-12-14 (not in use); the Signals page still works at /b/signals */
          <button type="button" className="hd-tile" onClick={() => navigate(`/b/${slugOf("signals")}`)}>
            <small>Markets</small>
            {rowsOf(signals).slice(0, 3).map((r, i) => (
              <span key={i}>{(r.head ?? "").replace("Markets — ", "")}: <b>{r.text.match(/→ ([^ ]+)/)?.[1]}</b> <em>{r.text.match(/\(([^)]+)\)\.?$/)?.[1]}</em></span>
            ))}
          </button>
        )}
        {finance && (
          <button type="button" className="hd-tile" onClick={() => navigate(`/b/${slugOf("finance")}`)}>
            <small>Money</small>
            <b>{rowsOf(finance).find((r) => r.head === "This month")?.text.split("·")[0]}</b>
            <span>{rowsOf(finance).find((r) => r.head === "Net worth")?.text.split(" (")[0]} net worth</span>
          </button>
        )}
        {network && (
          <button type="button" className="hd-tile" onClick={() => navigate(`/b/${slugOf("network")}`)}>
            <small>Network</small>
            <b><i className={`hd-dot ${quiet ? "ok" : "warn"}`} />{quiet ? "All quiet" : network.pill}</b>
            <span>{rowsOf(network).find((r) => /backup/i.test(r.head ?? ""))?.text}</span>
          </button>
        )}
        {inbox && (
          <button type="button" className="hd-tile" onClick={() => onAsk("/inbox-triage")}>
            <small>Inbox</small>
            <b>{inbox.split(",")[0]}</b>
            <span>{inbox.split(",")[1]?.trim()} · tap to triage</span>
          </button>
        )}
      </div>
    </div>
  );
}
