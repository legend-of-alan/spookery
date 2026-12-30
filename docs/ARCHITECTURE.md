# Architecture

Product principles, repo layout, and the edges between crates.

## Principles

1. **Text is the source of truth.** If people and models can't diff it, it doesn't belong in the product.
2. **Numbers live in code.** Dice and outcomes come from the engine. Models narrate after the tools return.
3. **Idle worlds are boring on purpose.** Shops keep living while the players are away, but the plot doesn't finish itself.
4. **Clients are swappable.** A terminal, Discord, voice or graphics client is a shell, not a second product.
5. **The engine proves the format.** A feature that can't be written as a pack field isn't a feature.

## How this differs

The model does not keep the world. It can talk, and it can queue verbs for the engine to run. Dice, items, and areas change only inside a round. The journal records each round that changed something. Replay repeats the recorded rolls. `spook verify` checks the journal. A player reads a note only when it is left to that character or lies where they stand, and never sees a flag.

Inspired by Bevy's data-oriented ECS, modular crates and fast builds, Old School RuneScape's tick runtime and Baldur's Gate 3's small-party play.

## Repo layout

```text
README.md              how to build and play
docs/                  guides and references, indexed in docs/README.md
packs/                 demo-d20, the demo to play first
tests/packs/           docks, the one test pack: a fixture the tests copy, not a game
.claude/skills/        the author-pack skill
crates/
  protocol/            spookery-protocol: the message envelope, its payloads, and the command table
  engine/              spookery-engine: world model, rules, rounds, and journal
  agent/               spookery-agent: the reusable GM brain: connection, model, context (the host's state as the agent has read it), observation (what the model reads first on a turn), tool and turn (the loop that runs one GM turn)
  agent-eval/          spookery-agent-eval: the agent eval harness: case (the case folder), trial (one pass of a case on its own host), judge (the model call that picks the better of two transcripts, or two sets of them) and compare (pairing two out folders' trials, and the report)
    cases/             the shipped cases on the docks pack, listed in docs/agent-evals.md
  client-net/          spookery-client-net: ws, the WebSocket connection to the game port, and assets, which downloads a pack's asset bundle once and caches it by hash
  client-ui/           spookery-client-ui: player (the human client), terminal (plain lines or the play window), text
  model/               spookery-model: http_model (the HTTP client the AI GM runs on) and chat_completions (the request and reply it speaks)
  host/                spookery-host: the host, the game port's WebSocket endpoint, the asset bundle beside it, GM commands, claims, connections, heartbeat
  spook/               package and binary spook, library spookery, with ai_gm (the AI GM client)
    tests/features/    BDD scenarios
```

`spook run`, `spook play` and `spook ai-gm` are one bundled implementation of the protocol. `protocol`, `agent`, `client-net` and `model` are built so others can write their own clients and GMs against the same host.

## Crates

`.github/workflows/ci.yml` lists every allowed crate edge and feature, and fails any other. Beyond that list:

- `protocol`, `agent`, `client-net`, `client-ui` and `model` are MIT licensed, so their dependencies must be permissive.
- `engine` is synchronous and depends only on `protocol`. It logs through `tracing`.
- `agent` is async but runtime-free: it never builds, enters or blocks on a runtime.
- `client-net` and `client-ui` talk to the host only over the wire, and `client-ui` reaches it only through `client-net`.
- `model` is the AI GM's `Model` over HTTP chat completions. It never reaches the host.
- `agent-eval` runs cases through the real host and agent, so it is AGPL like `engine` and `host`. It depends on `agent`, `client-net`, `engine`, `host`, `model` and `protocol`, and only `spook` imports it, behind its `agent-eval` feature, which `default` leaves off.
- `spook` is the clap binary, and its `host` and `client` features each build alone.
- Crates other than `spook` keep sources at the crate root (`lib.rs`, not `src/lib.rs`).
- The host's port and wire format are in `docs/protocol.md`.
- The public surface is the `pub mod` and re-export lists in `crates/engine/lib.rs`, and the `unreachable_pub` lint enforces it.
