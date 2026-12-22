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
  return (
    <div className="sp-page">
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
                  <span className="sp-up-name">{u.name}</span>
                  <span className="sp-up-why">{u.reason}</span>
                </a>
              ))}
        </div>
        {failed && <p className="sp-note">Couldn't reach Loki just now. Your pinned links are in start-links.toml.</p>}
      </section>

      <section className="sp-groups" aria-label="Pinned links">
        {(data?.groups ?? []).map((g) => (
          <div key={g.name} className="sp-group">
            <h3 className="sp-h">{g.name}</h3>
            <ul>
              {g.links.map((l) => (
                <li key={l.id}>
                  <a href={l.url}>{l.name}</a>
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
