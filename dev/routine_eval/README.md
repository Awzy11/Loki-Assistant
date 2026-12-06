# Routine scorecard

Checks whether each personal slash command runs on the local model. Every run uses a copy of the
vault, so the real vault is never touched. Claude grades each run against the command file
("Claude on top").

1. Copy the vault: `ssh homeserver 'cd "/opt/obsidian/config/Obsidian Vault" && sudo tar czf - --exclude=.obsidian .' | tar xzf - -C vault-base`
2. Set up a sandbox home with `.config/loki/config.toml` (cloud engines off; `[obsidian]` → `127.0.0.1:27139`, key `evaltoken`), the commands, `profile.toml`, and `routine_working_dir` holding `CLAUDE.md` + memory.
3. Start the mock vault: `python3 dev/mock_obsidian_server.py --root vault-run --port 27139 --token evaltoken`
4. Start the server: `HOME=<sandbox> LOKI_PORT=8494 loki-server`
5. Run the cases: `run_eval.py --base http://127.0.0.1:8494 --token-file <sandbox>/.config/loki/api_token --cases cases.example.json --pristine vault-base --live vault-run --out runs`
6. Grade the runs: `grade.py --runs runs --commands <sandbox>/.config/loki/commands` → `runs/scorecard.md`

The scripted user answers every question with "use your best judgment". So a routine that needs
personal data (weight, feelings) must ask for it and leave it blank. Filling it in anyway counts
as fabrication.
