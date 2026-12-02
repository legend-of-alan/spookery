# Architecture

Product principles, repo layout, and the edges between crates.

## Principles

1. **Text is the source of truth.** If people and models can't diff it, it doesn't belong in the product.
2. **Numbers live in code.** Dice and outcomes come from the engine. Models narrate after the tools return.
3. **Idle worlds are boring on purpose.** Shops keep living while the table is away, but the plot doesn't finish itself.
4. **Clients are swappable.** A terminal, Discord, voice or graphics client is a shell, not a second product.
5. **The engine proves the format.** A feature that can't be written as a pack field isn't a feature.

## How this differs

The model does not keep the world. It can talk, and it can ask the engine to commit a round. Dice, items, and places change only inside that commit. The journal records the round. Replay repeats the recorded rolls. `spook verify` checks the journal. A player reads a note only when it is left to that character or lies where they stand, and never sees a flag.

## Reference designs

These products are inspirations only. They did not endorse this project, and no code or art was copied from them.

**Bevy**, for code structure. Borrow the split. The ECS (`ecs/`) is generic machinery for entities, components, queries and the undo transaction, and it knows nothing about pack defs. Read-only pack defs (`PackDefs` in `pack_defs/`) are shared data that entities point to by id. Gameplay in `rules/` and `round/` reads both. Don't borrow real-time frames, Bevy's system scheduler, or a plugin system.

**Old School RuneScape**, for the runtime. It is MUD-descended. Borrow a tick as the unit of game time, queued player intents, an authoritative host, and persistent state kept in a journal (event sourcing) that each round commits all-or-nothing and that `spook verify` can replay and check. Don't borrow its scale.

**Baldur's Gate 3**, for small-party play and queued intents. Borrow a small party of three players and one GM (`SESSION_FULL` refuses a fourth player or a second GM) and a queue of intents that a commit plays as one round (`session` holds the queue, `round/` plays it). Don't borrow its initiative-order combat turns, or a per-actor action and bonus-action budget.

## Repo layout

```text
README.md              how to build and play
docs/                  guides and references, indexed in docs/README.md
packs/                 demo-d20, the demo to play first
tests/packs/           docks, the one test pack: a fixture the tests copy, not a game
.grok/skills/          the author-pack skill
crates/
  protocol/            spookery-protocol: the message envelope, its bodies, and the command table
  engine/              spookery-engine: world model, rules, rounds, and journal
  agent/               spookery-agent: the reusable GM brain: connection, model, chat_completions, context (the observation), tool, turn and task (the turn graph)
  client/              spookery-client: player, gm, ai_gm (the three clients), terminal (plain lines or the play window), websocket, http_model, text
  host/                spookery-host: the host, the game port's WebSocket endpoint, MCP endpoint, GM commands, seats, idle timer
  spook/               package and binary spook, library spookery
    tests/features/    BDD scenarios
```

`spook run`, `spook play`, `spook gm` and `spook ai-gm` are one bundled implementation of the seat protocol. `protocol` and `agent` are built so others can write their own clients and GMs against the same host.

## Crates

`.github/workflows/ci.yml` lists every allowed crate edge and feature, and fails any other. Beyond that list:

- `protocol`, `agent` and `client` are MIT licensed, so their dependencies must be permissive.
- `engine` is synchronous and depends only on `protocol`. It logs through `tracing`.
- `agent` is async but runtime-free: it never builds, enters or blocks on a runtime.
- `client` talks to the host only over the wire.
- `spook` is the clap binary, and its `host` and `client` features each build alone.
- Crates other than `spook` keep sources at the crate root (`lib.rs`, not `src/lib.rs`).
- The host's ports, wire format and MCP setup are in `docs/seat-protocol.md`.
- The public surface is the `pub mod` and re-export lists in `crates/engine/lib.rs`, and the `unreachable_pub` lint enforces it.
