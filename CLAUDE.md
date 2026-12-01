# CLAUDE.md

Guidance for coding agents.

- Before writing or reviewing code, read [docs/STYLE-GUIDE.md](docs/STYLE-GUIDE.md) and [docs/concept-map.md](docs/concept-map.md).
- Before writing and reviewing tests, read [docs/TESTING-PRINCIPLES.md](docs/TESTING-PRINCIPLES.md).
- For design and refactors, read [docs/DESIGN-PRINCIPLES.md](docs/DESIGN-PRINCIPLES.md) and [docs/ARCHITECTURE.md](docs/ARCHITECTURE.md).
- For design and refactors of the engine, also read [docs/ENGINE-ARCHITECTURE.md](docs/ENGINE-ARCHITECTURE.md).
- [CONTRIBUTING.md](CONTRIBUTING.md) for issue labels, PR titles and CI.

Spookery is a Rust workspace that hosts a "pack" (a folder of YAML rules and Markdown pages) as a living world for up to three players and one GM. The GM may be a human or a model, but only the engine changes the world: dice are seeded, every commit is journaled, and `spook verify` replays the journal to prove the save.

## Before you write

- Delete, reuse or derive before you add. Do not add a type, helper or flag that one caller needs.
- Name things by the Naming rules in [docs/STYLE-GUIDE.md](docs/STYLE-GUIDE.md). Reuse a word the code already has, and take the canonical word from `docs/concept-map.md`. Do not coin a word, and do not use a metaphor.
- Say it once. When docs and code disagree, fix the one that is wrong in the same PR.

## Commands

The Rust version is pinned in `rust-toolchain.toml`. CI runs exactly these, and all must be clean:

```sh
cargo fmt --all -- --check
cargo clippy --workspace --all-targets --locked -- -D warnings
cargo build --workspace --locked
cargo test --workspace --locked
```

Narrower runs:

```sh
cargo test -p spookery-engine --lib
cargo test -p spook --test integration engine_guarantees
cargo test --workspace --test features_host --test features_world
cargo test -p spook --test features_world -- --name "Locked exit"
```

`--name` matches scenario titles, not file names, and each program prints a `0 scenarios` summary for every folder with no match.

`spook run <pack>` writes `state/` into the pack it is given, so run it on a copy and never on `packs/*` or `tests/packs/*`. Pack authoring is in `.grok/skills/author-pack/SKILL.md`.

## Tests and docs wired together

- Scenarios live in `crates/engine/tests/features/<folder>` and `crates/spook/tests/features/<folder>`. A new spook folder runs without being listed, and a new step module is registered with `#[path]` in `features_host.rs` or `features_world.rs`.
- Every `##` section of `docs/engine-guarantees.md` cites feature files that exist (`engine_guarantees` test).
- Every YAML fence in `docs/pack-reference.md` forms a pack that `spook check` accepts (`pack_reference` test).
- Every backticked file path, Rust path and CamelCase name in this file and `docs/*.md` exists under `crates/` (`doc_code_names` test), so a rename updates the docs in the same PR. The principles and style guides check file paths only, because they name std types, counterexamples and hypotheticals.
- `tests/packs/docks` is the one test pack. Tests copy it with `testing::copy_pack` and never write into `packs/` or `tests/packs/`. A pack file edit there moves its `pack_rev`, so `crates/protocol/sessions/v10.jsonl` and `docs/seat-protocol.md` move with it.

## PRs

- Use `Closes #N` only as the closing keyword. Elsewhere write "issue #N" or "PR #N", never a bare `#N`.
- Never merge a PR. Never force-push or rebase a pushed branch. Merge `main` into it instead.
