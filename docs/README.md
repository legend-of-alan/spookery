# Docs

Start with the [README](../README.md) to build and play. This page points at everything else.

| Doc | What it's for |
| --- | --- |
| [Engine guarantees](engine-guarantees.md) | What the engine promises. The feature files test it, and they win if the two disagree. |
| [Write your first pack](first-pack.md) | A walkthrough that starts from `spook new` and makes your first edits. |
| [Pack reference](pack-reference.md) | Every pack field, for people and agents writing packs. |
| [Expressions](spec.md) | The small number language pack fields use, like `2d6` or `self.might`. |
| [Seat protocol](seat-protocol.md) | The seat protocol for player clients and GMs, including how to point a coding agent at the host. |
| [Concept map](concept-map.md) | The one word each concept gets in code, and the synonyms banned for it. |
| [CONTRIBUTING](../CONTRIBUTING.md) | Issue rules and running the tests. |

Further down this page you'll find the [glossary](#glossary), [host options](#host-options), [GM setup](#game-master), [what the model sees](#privacy) and the [license](#license).

Do not restore `docs/legacy_architecture/` or `docs/adr/`.

## Principles

1. **Text is the source of truth.** If people and models can't diff it, it doesn't belong in the product.
2. **Numbers live in code.** Dice and outcomes come from the engine. Models narrate after the tools return.
3. **Idle worlds are boring on purpose.** Shops keep living while the table is away, but the plot doesn't finish itself.
4. **Clients are swappable.** A terminal, Discord, voice or graphics client is a shell, not a second product.
5. **The engine proves the format.** A feature that can't be written as a pack field isn't a feature.

## How this differs

The model does not keep the world. It can talk, and it can ask the engine to commit a round. Dice, items, and places change only inside that commit. The journal records the round. Replay repeats the recorded rolls. `spook verify` checks the journal. A player reads a note only when it is left to that character or lies where they stand, and never sees a flag.

## Glossary

| Term | Meaning |
|---|---|
| **Spookery** | The project name. The library is `spookery`. The package and binary are `spook`. |
| **Pack** | A folder of text that is the world: its pack files and its current state. |
| **Seat** | One place at the table. Each player character is a seat, and the GM is one more. |
| **`spook`** | The program that loads a pack. It is the only thing that writes the pack's state. |
| **Engine** | The code that decides what is legal, rolls attempts and decides what each seat sees. |
| **Path** | A way from one place to another, one-way or both, in `world/map.yaml`. It is an entity, `path:<id>`, whose id is its `id`, or else its two place ids joined by a dot, and a door is a path's `open` flag. |
| **Exit** | A path as seen from a place it leaves. It reads as its path's `name`, or else as the name of the place it goes to. |
| **Tick** | The only unit of game time. The engine counts world time in ticks. The engine knows no day or hour: a pack names its own cycles, such as a day or a tide, in `rules/budget.yaml`. Talking takes no ticks. Moving and acting do. Players and the GM see plain ticks. |
| **Speech** | One spoken line on the session tape. The command that writes it is `say`. Talking takes no ticks. |
| **Round** | One batch of work, in which queued intents are settled together and the results are journaled. A round writes some ticks, but it is not a unit of time. |
| **Intent** | A queued verb or habit, from a player, the GM or the engine's scheduler. |
| **Effect** | A checked change to the world, produced from an intent. |
| **Expression** | A number in a rule. An integer, dice such as `2d6` or `2d20kh1`, a meter read such as `self.might`, and `+`, `-`, `*`, `/`, `min`, and `max`. A condition's value does not roll dice. |
| **GM** | The storyteller seat. Usually an agent that talks to the MCP endpoint. `spook ai-gm` is the built-in model GM. |
| **Log** | A `tracing` event about what `spook` did, for an operator or developer. `spook run`, `spook ai-gm` and the `spook play` window write theirs to `logs/` under the directory they start in, and `spook run` names the file on stderr. Other commands log to stderr. The journal and the tape are the game record. Neither is a log. |

## Repo layout

```text
README.md              how to build and play
docs/                  guarantees, first-pack guide, pack reference, expressions, seat protocol, this file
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

## Engine layers

Each box is a layer of `crates/engine`, and imports point down. The Base modules do not import each other. `lib.rs` only re-exports and `testing.rs` only serves tests, so neither is a layer.

```mermaid
flowchart TB
  check["check.rs"]
  subgraph R [Round]
    session["session/"]
    round["round/"]
    replay["replay.rs"]
  end
  store["store/"]
  subgraph L [Loader]
    loader["loader/"]
    diagnostic["diagnostic.rs"]
  end
  rules["rules/"]
  subgraph W [World]
    game["game.rs, game/"]
    intent["intent.rs"]
  end
  subgraph B [Base]
    ecs["ecs/"]
    defs["pack_defs/"]
    hash["hash.rs"]
  end
  check --> R
  R --> store
  store --> L
  L --> rules
  rules --> W
  W --> B
```

## Host options

These are the host options and the commands that touch a save.

| Option or command | What it does |
| --- | --- |
| `--addr <addr>` | Sets the game address. The default is `127.0.0.1:9737`, and plain `127.0.0.1` means that same port. Only loopback is allowed. Anything else is refused before the pack opens. |
| `--mcp-addr 127.0.0.1:<port>` | Sets the MCP endpoint's address. By default it's the game port plus one, so `127.0.0.1:9738`. |
| `spook status <pack>` | Prints the host digest. It doesn't write the pack. |
| `spook round <pack>` | Plays one round and writes `state/`. |
| `spook migrate <pack>` | Brings the save to the current pack files. Before round 1, it builds the starting save again. |
| `spook verify <pack>` | Replays the journal and checks the save byte for byte. It does not write the pack, take the lock, or bind a port. |

Each commit that changes the save appends one journal record under `state/journal`, and the first commit stores a replay base there. `verify` prints `verified <n> records, state_rev <r>` when the save matches. A fresh copy has never committed, so verify prints `verified 0 records, state_rev 0`. A later commit from a running host is ignored, because verify reads the save once and stops at that counter.

```sh
cp -r tests/packs/docks /tmp/docks
spook round /tmp/docks
spook verify /tmp/docks
```

While `spook run` serves a pack, `round` and `migrate` on that pack exit 1 with `COMMIT_CONFLICT` and write nothing. Stop `spook run` to use them.

At a terminal, `spook play` opens a game window: the transcript on the left, the place and the places past its exits on the right, a tab box with your meters (F2), what you carry (F3) and your notes (F4), and the line you type at the bottom. Pressing the open tab's key again hides the box. From 120 columns the place and the tab box stand side by side. F1 shows the commands you can use, and Esc closes them. Tab completes a command, Up and Down walk what you typed, PgUp and PgDn scroll the transcript, and typing quit or Ctrl+C releases your character. Piped, or with `--plain`, it prints plain lines instead, which suits screen readers. `--raw` prints each protocol message as one JSON line.

If you join as a character who's already seated, `spook play` exits 1 with `That character is already taken. [SEAT_TAKEN]`. A fourth player gets `The session is full. [SESSION_FULL]`.

`spook` builds with both the `host` and `client` features by default. To build just one, pass `--no-default-features --features host` or `--no-default-features --features client`.

## Game master

### No GM

You can leave the GM seat empty. Then nobody narrates and no model gets called. Speech goes on the tape without moving the clock, and each verb commits as its own round.

If a verb leaves every seated player busy, the clock runs on until they arrive.

### Model GM

`spook ai-gm` puts a model in the GM seat. It doesn't start the host, so run `spook run` first.

It posts to `{SPOOK_GM_URL}/chat/completions` with four tools. Three are the GM seat's commands: `perceive`, `say` and `queue`, with the parameters `crates/protocol/schema/client.json` gives them. The fourth, `end_turn`, plays the round: the AI GM sends `commit` for it.

Each turn is a loop. A player's speech or a queued verb starts it. The model calls tools, and each call goes to the host as it is. The host's reply comes back as that call's result, refusals included, so the model can look around first, try again after a refusal, and queue verbs for several NPCs before it ends the turn. After `end_turn` it gets the rolls and can say what happened. The turn ends when the model answers with no tool calls.

The engine still decides every effect. A turn commits when a verb is queued, and it commits that verb itself when the model stops without `end_turn`. A turn stops after 20 model calls and prints a `model call limit` warning. If a command goes out and its reply can't be read, `spook ai-gm` stops and names the command, because the host may have applied it. Start it again and it reads the host afresh.

You need all three of these. There's no default URL.

| Variable | What it holds |
| --- | --- |
| `SPOOK_GM_KEY` | Your API key, sent as a bearer token. It's read from the environment, never from the pack. |
| `SPOOK_GM_URL` | The endpoint origin, including the `/v1` prefix your provider documents. |
| `SPOOK_GM_MODEL` | The model name to send. |

If one is missing, `spook ai-gm` prints `<NAME> is unset` and exits 1 before it connects. It checks them in the order shown in the table.

For xAI:

```sh
SPOOK_GM_KEY=your-key SPOOK_GM_URL=https://api.x.ai/v1 SPOOK_GM_MODEL=grok-4.20-0309-non-reasoning spook ai-gm
```

For Claude, through its chat-completions endpoint. Swap in whichever Claude model you want.

```sh
SPOOK_GM_KEY=your-key SPOOK_GM_URL=https://api.anthropic.com/v1 SPOOK_GM_MODEL=claude-sonnet-4-5 spook ai-gm
```

For [Ollama](https://ollama.com) on your own machine:

```sh
ollama pull qwen2.5:0.5b
SPOOK_GM_KEY=ollama SPOOK_GM_URL=http://127.0.0.1:11434/v1 SPOOK_GM_MODEL=qwen2.5:0.5b spook ai-gm
```

If the provider refuses a call, stderr shows `model call returned <status>: <text>`. The text is the provider's error on one line, cut to 200 characters, with your key replaced by `[key]`.

Each model call is one line in the `spook ai-gm` log file: the model id, the attempts, the time it took and, when the reply has them, its `prompt_tokens`, `completion_tokens`, `cached_tokens` and `reasoning_tokens`. That file is where spend data collects, with no setting to change.

`crates/spook/tests/integration/live_round.rs` plays one real round against whatever those variables point at. It's ignored by default. CI runs it as described in [Live AI CI](../CONTRIBUTING.md#live-ai-ci).

### Human GM

`spook gm` puts you in the same GM seat. Run `spook run` first, then:

```sh
spook gm
```

Type `help` to see the GM commands. A line is a command the hello listed, then its arguments: `queue mira restock_lamp_oil`, `say as aldric Mind the counter.` (heard where Aldric stands), or a JSON object such as `say {"to": {"place": "docks_shop"}, "text": "..."}`. `spook gm --raw` prints each message as one JSON line instead.

`spook gm` and `spook ai-gm` connect to the GM seat on `/gm` on the game port, so `--addr` points them. If you started the host with `--addr 127.0.0.1:0`, the OS picks the port and the listening line tells you: pass `game` to `--addr`.

## Privacy

`spook ai-gm` sends game text to whatever server `SPOOK_GM_URL` names. There's no default. The key comes from `SPOOK_GM_KEY` in your environment and never lives in the pack.

Each call is one chat-completions POST. The body has the model name, `"stream": false`, the four tools and the turn's conversation so far.

The conversation starts with one user message, a bounded JSON prompt. It holds the last 16 lines of speech this process has handled, the new player lines, the menu, the queued intents, what started the turn (`cause`) and who is seated. Then come the model's tool calls and the host's reply to each: the views it perceived, the speech, the queue replies and refusals, and after `end_turn` the rolls and their dice lines. The conversation lasts one turn. The next turn starts again from a new prompt.

The views are trimmed on purpose. A player's view is only a room census: it drops notes. An NPC's view keeps its notes.

A view does include the Markdown body of its place and of the viewer and each cast member it sees. Each body is cut at 800 characters.

It never sends `save.yaml` or the tape file. Those stay on disk in the pack. A new `spook ai-gm` process starts fresh and remembers nothing from the last one.

Logs carry no game text. `spook run`, `spook ai-gm` and the `spook play` window write them to `logs/<command>-<time>-<pid>.log` in the directory they start in, never inside `state/`, and other commands write them to stderr. By default those files hold seat and round events and each model call's model id, attempts, time and token counts, never the prompt or the reply. The exception is `rmcp` at `debug` or `trace`, which logs whole MCP messages.

## License

The engine is open source under AGPL-3.0. Runtime code, its tests, and the repo's tooling and scripts are AGPL-3.0-or-later.

The `spookery-protocol`, `spookery-agent` and `spookery-client` crates are MIT, so a game client can reuse the wire codec, the GM brain and the connection freely. Docs, schemas and packs are CC BY 4.0.

The copyright and license split are in [NOTICE](../NOTICE). The full terms are in [LICENSE-AGPL](../LICENSE-AGPL), [LICENSE-MIT](../LICENSE-MIT) and [LICENSE-CC-BY](../LICENSE-CC-BY).
