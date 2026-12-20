//! `loki-tool`: runs one Loki feature on its own, for a person with their own copy (no server, no vault).
//! Everything lives in the tool's own folders (`ToolHome`): settings in `~/.config/loki-tools/<tool>/`,
//! notes and data in `~/.local/share/loki-tools/<tool>/`. The AI engine is the tool's own setting.
//!
//!   loki-tool <tool> paths                 where this tool keeps its settings and notes
//!   loki-tool <tool> engine                which AI engine is set (never shows a key)
//!   loki-tool <tool> ask "<question>"      one question to the tool's own AI engine
//!   loki-tool fitness [YYYY-MM-DD]         the training week from the tool's notes, as JSON
//!   loki-tool library                      the Library groups from the tool's notes, as JSON
use loki_lib::providers::Message;
use loki_lib::tool_home::{EngineSetting, ToolHome};

const USAGE: &str = "usage: loki-tool <tool> paths | engine | ask \"<question>\"\n       loki-tool fitness [YYYY-MM-DD]\n       loki-tool library";

#[tokio::main]
async fn main() {
    let args: Vec<String> = std::env::args().skip(1).collect();
    if let Err(e) = run(&args).await {
        eprintln!("{e}");
        std::process::exit(1);
    }
}

async fn run(args: &[String]) -> anyhow::Result<()> {
    let (Some(tool), rest) = (args.first(), args.get(1..).unwrap_or_default()) else { anyhow::bail!(USAGE) };
    let home = ToolHome::for_tool(tool)?;
    match (tool.as_str(), rest.first().map(String::as_str)) {
        (_, Some("paths")) => {
            println!("settings: {}", home.settings_path().display());
            println!("notes:    {}", home.notes()?.root().display());
        }
        (_, Some("engine")) => match home.load()?.engine {
            None => println!("no engine set: add [engine] to {}", home.settings_path().display()),
            Some(e @ EngineSetting::OpenaiCompatible { .. }) => println!("{e:?}"),
            Some(e @ EngineSetting::ClaudeCode { .. }) => println!("{e:?} (uses your own signed-in Claude Code)"),
        },
        (_, Some("ask")) => {
            let q = rest.get(1..).unwrap_or_default().join(" ");
            if q.trim().is_empty() {
                anyhow::bail!(USAGE);
            }
            let reply = home.engine()?.chat(&[Message::user(q)], &[]).await?;
            println!("{}", reply.content);
        }
        ("fitness", week) => {
            let notes = home.notes()?;
            let today = chrono_today();
            let v = loki_lib::fitness::overview(&notes, &today, week).await;
            println!("{}", serde_json::to_string_pretty(&v)?);
        }
        ("library", None) => {
            let notes = home.notes()?;
            let groups = loki_lib::library::groups(&notes, true).await;
            println!("{}", serde_json::to_string_pretty(&groups)?);
        }
        _ => anyhow::bail!(USAGE),
    }
    Ok(())
}

fn chrono_today() -> String {
    loki_lib::conversation_log::date_format("%Y-%m-%d").unwrap_or_default()
}
