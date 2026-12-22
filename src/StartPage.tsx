import { useEffect, useState } from "react";
import { getStart, type StartData } from "./transport";
import { navigate } from "./router";

/** The browser home page: search, the Needs-you count, links picked for now, and pinned groups.
 *  The links and the rules that pick them come from start-links.toml on the server; nothing here asks a model. */
export default function StartPage() {
  const [data, setData] = useState<StartData | null>(null);
  const [failed, setFailed] = useState(false);
  const [q, setQ] = useState("");

  useEffect(() => {
    getStart().then(setData).catch(() => setFailed(true));
  }, []);

  function search(e: React.FormEvent) {
    e.preventDefault();
    const term = q.trim();
    if (term) window.location.href = (data?.search ?? "https://search.brave.com/search?q=") + encodeURIComponent(term);
  }

  const waiting = data?.needs_you ?? 0;
  const now = new Date();
  const h = now.getHours();
  const hello = h < 5 ? "Late night" : h < 12 ? "Good morning" : h < 18 ? "Good afternoon" : "Good evening";
  const day = now.toLocaleDateString([], { weekday: "long", day: "numeric", month: "long" });
  return (
    <div className="sp-page">
      <p className="sp-hello">
        <span className="sp-mark">LOKI</span> {hello}. <span className="sp-date">{day}</span>
      </p>
      <header className="sp-top">
        <form className="sp-search" role="search" onSubmit={search}>
          <input type="search" value={q} onChange={(e) => setQ(e.target.value)} placeholder="Search with Brave" aria-label="Search with Brave" autoFocus />
          <button type="submit" className="loki-chipbtn">Search</button>
        </form>
        <button type="button" className="sp-needs" onClick={() => navigate("/tasks")}>
          {data === null ? "Needs you …" : waiting === 0 ? "Nothing needs you" : `${waiting} need${waiting === 1 ? "s" : ""} you`}
        </button>
      </header>

      <section className="sp-up" aria-labelledby="sp-up-h">
        <h2 id="sp-up-h" className="sp-h">Up next</h2>
        <div className="sp-up-row">
          {data === null
            ? Array.from({ length: 4 }, (_, i) => <div key={i} className="sp-up-card sp-skel" aria-hidden="true" />)
            : data.up_next.map((u) => (
                <a key={u.id} className="sp-up-card" href={u.url}>
                  <span className="sp-up-name"><Badge name={u.name} />{u.name}</span>
                  <span className="sp-up-why">{u.reason}</span>
                </a>
              ))}
        </div>
        {failed && <p className="sp-note">Couldn't reach Loki just now. Your pinned links are in start-links.toml.</p>}
      </section>

      <section className="sp-groups" aria-label="Pinned links">
        {(data?.groups ?? []).map((g) => (
          <div key={g.name} className="sp-group">
            <h3 className="sp-h sp-gh">{g.name}</h3>
            <ul>
              {g.links.map((l) => (
                <li key={l.id}>
                  <a href={l.url}><Badge name={l.name} />{l.name}</a>
                </li>
              ))}
            </ul>
          </div>
        ))}
      </section>
      {data && !data.custom_links && <p className="sp-note">These are the sample links. Copy docs/start-links.example.toml to ~/.config/loki/start-links.toml to make them yours.</p>}
    </div>
  );
}

/** A small letter badge, drawn here: no favicons are fetched, so the link list never leaves the network. */
const TINTS = ["#35e0a1", "#2bd9e8", "#e8b84d", "#a77bff", "#7ff0c4", "#e0915a"];
function Badge({ name }: { name: string }) {
  const words = name.replace(/[^A-Za-z0-9 ]/g, " ").trim().split(/\s+/);
  const letters = (words.length > 1 ? words[0][0] + words[1][0] : name.slice(0, 2)).toUpperCase();
  let n = 0;
  for (const c of name) n = (n * 31 + c.charCodeAt(0)) >>> 0;
  return <span className="sp-badge" style={{ ["--tint" as string]: TINTS[n % TINTS.length] }} aria-hidden="true">{letters}</span>;
}
