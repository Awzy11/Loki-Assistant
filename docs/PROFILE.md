# The profile: how Loki learns your vault

Loki does not assume a folder layout. Where your inbox, daily notes, backlog and archive live is described in one small file:

    ~/.config/loki/profile.toml        (or the path in $LOKI_PROFILE)

Every field is optional. Anything you leave out uses a **blank-vault default** (plain folder names: `Inbox`, `Daily`, `Weeks`, `Backlog`,
`Archive`, `Notes`, …). Folder names are relative to the vault root, with no leading or trailing slash.

## Starting points

| You want | Do this |
| --- | --- |
| A fresh, simple vault | No file needed. Loki uses the defaults above. |
| The Zettelkasten + Personal Scrum layout this project grew up with | Copy `packs/scrum-zettelkasten/profile.toml` to `~/.config/loki/profile.toml`. |
| Your own layout | Start from either, change the folder names. |

## What it controls today

```toml
[vault]
inbox = "..."     # raw captures; new notes Loki files for you land here
daily, weeks, months, quarters = "..."
backlog = "..."   # tagged action items waiting for a sprint
projects, notes, mocs, sources, reference = "..."
templates = "..."
archive = "..."   # finished work; Loki files closed backlog items here and never writes into it otherwise
agent = "..."     # your AI routines and run notes; Loki edits here only after you confirm

[backlog]
areas = ["Tech", "Home"]   # one subfolder per area under the backlog and the archive; leave empty for a flat backlog
```

Loki never writes on its own into `archive`, `templates`, `agent`, `daily` or `.obsidian`. Those protections follow your folder names.

## Safety

If `profile.toml` exists but is wrong (a folder that escapes the vault, two roles pointing at the same folder, a typo in a path you named
with `$LOKI_PROFILE`), the server **refuses to start** and says why. It will not guess and quietly write to the wrong place.

## Status

Backlog editing, the Notes page, Extract's inbox filing and the routine-edit guard read the profile now. The remaining places that still
assume the numbered layout (the Today, Sprint, Needs-you and Rhythm dashboards and their note parsers) are being moved over one module at
a time; until then they only work with a vault that matches `packs/scrum-zettelkasten`. Frontmatter fields and routines (BOD/EOD/BOW/EOW)
become configurable next.
