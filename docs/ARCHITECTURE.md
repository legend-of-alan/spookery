# Architecture

How the Spookery repo and crates are laid out, and the edges between them.

## Repo layout

```text
README.md              how to build and play
docs/                  guarantees, first-pack guide, pack reference, expressions, seat protocol, the docs index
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
- Engine modules are `pub(crate)` except `entity`, `ecs` and `round`. The rest of the public surface is the re-export list in `crates/engine/lib.rs`, and the `unreachable_pub` lint enforces it.
