# Contributing

Thanks for looking. Loki is a small project with a clear direction (see ROADMAP.md): self-hosted, local-first, nothing phones home.

- **Issues first.** For anything bigger than a typo, open an issue so we agree on the shape before you write code.
- **Build and test.** `npm install`, then `npm run build` for the front end; `cd src-tauri && cargo test --lib` for the Rust side. Both must pass.
- **Keep it personal-data free.** No real names, addresses, hosts or keys in code, tests, docs or screenshots. Use the placeholders you see in `config.example.toml` and the starter pack.
- **Profile over hard-coding.** Folder names, headings, labels and people belong in `profile.toml`, not in Rust or TypeScript. If you need a new one, add a profile field with a blank-vault default.
- **License.** By contributing you agree your work is released under the Apache License 2.0.

## How pull requests land

This repository is published from the maintainer's development repository: each commit here is a snapshot of one commit there (its `Loki-Source:` trailer names it). So a pull request is not merged with GitHub's button. Instead:

1. Open the PR against `main` as usual. Review and discussion happen here.
2. When it's accepted, the maintainer applies it in the development repository, crediting you with a `Co-authored-by` trailer (your GitHub noreply address).
3. The next publish brings it back here as a normal commit, and the PR is closed with a link to that commit.

Keep PRs small and focused, one change each: they are applied as patches, and small ones apply cleanly. Please don't rebase onto commits newer than the one you started from in the middle of a review; a fresh PR is easier.
