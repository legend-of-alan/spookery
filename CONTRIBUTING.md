# Contributing

Contributions are issues only for now. Open an issue, and pick the form that fits.

A pull request from outside this repository is closed with thanks.

Labels and PR titles are below, under Issues and PRs. Build and play steps are in [README.md](README.md).

A contributor license agreement (CLA) and a developer certificate of origin (DCO) are deferred.

Feature scenarios live under `crates/engine/tests/features` and `crates/spook/tests/features`. The engine runs them in one program and spook in two:

```sh
cargo test --workspace --test features_host --test features_world
```

`rust-toolchain.toml` pins the Rust version, and rustup installs it for you. Pull requests only run CI on Linux. Pushes to main also run it on macOS and Windows.

Dependencies use normal caret versions, like `"1.4"`. An exact `=` pin needs a written reason in a comment next to it.

## Issues and PRs

Issue titles are plain sentences. Every issue gets an area label, a size label, and a type label, which is `feature`, `refactor`, `bug` or `documentation`. It also gets a priority label from `P0` (most urgent) to `P3` (least urgent), except an `idea`, which carries none. A `refactor` changes structure, not behavior. Phases are milestones.

A PR squashes into one commit titled after the PR, so the title starts with the first letter of its issue's area label and ends with its size label, like `N: Rename Hangup to Close [S]`. CI checks it.

Design, style and testing conventions live in these files:

- [Design principles](docs/DESIGN-PRINCIPLES.md)
- [Style guide](docs/STYLE-GUIDE.md) (naming, logs and output)
- [Glossary](GLOSSARY.md) (the word each concept gets in code and docs)
- [Testing principles](docs/TESTING-PRINCIPLES.md)

## Live AI CI

The `Live AI` workflow runs the live round test (`crates/spook/tests/integration/live_round.rs`) against Ollama on pull requests that touch the model host. It also runs it against xAI weekly and on demand, never on pull requests, with the `XAI_API_KEY` repo secret passed in as `SPOOK_GM_KEY`. Without that secret the xAI job skips with a notice. The xAI model is `grok-4.20-0309-non-reasoning` unless the `SPOOK_XAI_MODEL` repo variable names another.

## Agent evals

`spook agent-eval` is behind the `agent-eval` feature. It reads the model's `SPOOK_GM_KEY`, `SPOOK_GM_URL` and `SPOOK_GM_MODEL` like `spook ai-gm`. To compare two GM setups, such as a prompt before and after a change, play the same cases with each into its own out folder and compare the two:

```sh
cargo build -p spook --features agent-eval --locked
target/debug/spook agent-eval run crates/agent-eval/cases/*/ --out runs/a --trials 3
target/debug/spook agent-eval run crates/agent-eval/cases/*/ --out runs/b --trials 3
target/debug/spook agent-eval compare runs/a runs/b --out comparison.json
```

`compare` has the judge model, the one `SPOOK_GM_MODEL` names, pick the better side of each pair on coherence, fun and immersion, and challenge, and of each case with 2 or more judged pairs on variety, in both orders. A pair is judged when both of its trials ended `done`. It makes no GM calls, so after a change to `crates/agent-eval/rubric.md` a rebuild and a second `compare` judge the same out folders again.

The `Agent eval` workflow (`.github/workflows/agent-eval.yml`) runs the same steps for two git refs. It runs only when dispatched by hand, never on pull requests, and spends xAI credit through the `XAI_API_KEY` repo secret: each case and trial is two GM trials and two judge calls, plus two variety calls per case with 2 or more judged pairs. Without the secret it skips with a notice.
