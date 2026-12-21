# Hosting

How to run a host, be the GM, and what a model GM is sent.

## Host options

These are the host options and the commands that touch a save.

| Option or command | What it does |
| --- | --- |
| `--addr <addr>` | Sets the game address. The default is `127.0.0.1:9737`, and plain `127.0.0.1` means that same port. Only loopback is allowed. Anything else is refused before the pack opens. |
| `--mcp-addr 127.0.0.1:<port>` | Sets the MCP endpoint's address. By default it's the game port plus one, so `127.0.0.1:9738`. |
| `--trim-after <rounds>` | On `spook run` and `spook round`, keeps at least the last `<rounds>` rounds in the journal and removes older whole bundles at each checkpoint. The journal then holds at most about `<rounds>` plus one bundle of closed rounds, plus the open bundle, and disk holds about `<rounds>` divided by `checkpoint_every`, plus four, full saves, plus the journal lines. At 300 seconds per idle round, 5,000 rounds is about 17 days. A bundle goes only whole, and the newest closed bundle always stays. Zero is refused before the pack opens. Without it every round is kept. |
| `spook status <pack>` | Prints the host digest. It doesn't write the pack. |
| `spook round <pack>` | Commits one round and writes `state/`. |
| `spook migrate <pack>` | Brings the save to the current pack files and stores their hash. Before round 1, it builds the starting save again. After round 1, it gives a row to each entity that newly carries a meter and despawns each entity the pack dropped, and the journal records both. |
| `spook verify <pack>` | Replays the journal and checks the save byte for byte, except that a save a crash left at another line or partway through a migrate passes, because the next start puts the checkpoint back. It does not write the pack, apart from an empty lock file, or bind a port. It takes the read lock, so it runs beside a live host, and a commit waits while it reads. |
| `spook fork <pack> <round> <dir>` | Writes a new pack at `<dir>` with the pack's files and the world as it stood after `<round>`. It only reads the pack, so it runs beside `spook run`. |
| `spook trace <pack> <from> [<to>]` | Prints rounds `<from>` to `<to>` as text, one event on each line, with the rule behind each effect. It only reads the pack, so it runs beside `spook run`. |

Each commit that changes the save appends one journal line under `state/journal`, and the first commit stores a replay base there. `verify` prints `replayed <n> lines, state_rev <r>` when the save matches. A fresh copy has never committed, so verify prints `replayed 0 lines, state_rev 0`. A commit waits while verify reads, as it waits for `spook status`, for as long as verify takes to play the rounds since the last pack change. When that pause is too long, stop the host, copy the pack, and verify the copy.

```sh
cp -r tests/packs/docks /tmp/docks
spook round /tmp/docks
spook verify /tmp/docks
```

While `spook run` serves a pack, `round` and `migrate` on that pack exit 1 with `COMMIT_CONFLICT` and write nothing. Stop `spook run` to use them.

At a terminal, `spook play` opens a game window: the transcript on the left, the place and the places past its exits on the right, a tab box with your meters (F2), what you carry (F3) and your notes (F4), and the line you type at the bottom. Pressing the open tab's key again hides the box. From 120 columns the place and the tab box stand side by side. F1 shows the commands you can use, and Esc closes them. Tab completes a command, Up and Down walk what you typed, PgUp and PgDn scroll the transcript, and typing quit or Ctrl+C releases your character. Piped, or with `--plain`, it prints plain lines instead, which suits screen readers. It prints the room when you arrive somewhere, when what keeps you busy changes, and when you ask with `look`, not after every round. `--raw` prints each protocol message as one JSON line.

If you join as a character another player already claimed, `spook play` exits 1 with `That character is already taken. [PC_TAKEN]`. A fourth player gets `The session is full. [SESSION_FULL]`.

`spook` builds with both the `host` and `client` features by default. To build just one, pass `--no-default-features --features host` or `--no-default-features --features client`.

## Fork a world

`spook fork <pack> <round> <dir>` writes a new pack at `<dir>`: a copy of `pack.yaml`, `world/`, `cast/`, `rules/` and `story/`, and `state/save.yaml` holding the world as it stood after `<round>`, with its `world_id` and dice seed. It has no journal, checkpoints or tape, so its scrollback starts empty, and the first `spook run` there starts a new journal. Its `last_round_at` is the time of the fork, so the first `spook run` plays no idle rounds for the time before it. The pack it reads is never written. Beside a running host it holds the rounds committed when it read the journal, and the host's next commit waits only for that read.

The journal holds the rounds from its base to its tip, and any other round is refused with `round <round> is not in the journal [NOT_IN_SPEC]`. When a journal line holds several rounds (`commit_every`), a round inside one forks the world after the line before it, and the first line of output names the round it reached. `<dir>` must be new or empty, and outside the pack.

### Try a rule change

1. `spook fork pack <round> trial`, with the host still running.
2. Edit the rules in `trial`, run `spook migrate trial`, then `spook run trial` and play on from that round with the same characters, items, places and dice.
3. If the change is good, stop the host, copy the edited rule files into `pack`, and run `spook migrate pack`. If it is bad, delete `trial`.

### Undo offline

Stop the host, move the pack aside, fork it back to its path at the last good round, and start the host again:

```sh
mv pack pack-old
spook fork pack-old <round> pack
spook run pack
```

Players reconnect and claim their PCs again, and their scrollback starts empty. `pack-old` keeps the full record of what happened.

### Back up a live world

`spook fork pack <tip round> backup` while the host runs. The tip round is the round `spook status` shows. The backup has no journal, so it is the smallest copy that opens.

## Trace past rounds

`spook trace <pack> <from> [<to>]` prints rounds `<from>` to `<to>` (`<to>` defaults to `<from>`) so you can search them, as in `spook trace pack 1 9999 | grep lamp_oil`. Every line starts `r<round>@<state_rev>` and one event word:

| Word | What follows |
| --- | --- |
| `round` | the time the round was played |
| `intent` | an intent queued for it, as JSON |
| `refusal` | a refusal, as JSON |
| `effect` | the id of the rule that made it, or `-` for the engine, then the effect as JSON |
| `dice` | a dice line as the round rolled it |
| `step` | a step off the standard order, as JSON |
| `row` | a row the journal line changed and its new value |
| `entry` | a row, the entry of it that changed, and its new value |
| `note` | why the round's effects, refusals, dice and steps are left out |

A journal line holds `commit_every` rounds, so the range widens to whole lines, its rows print after its last round, and stderr names the rounds it printed. A `<to>` past the tip ends at the tip. The engine plays the rounds again to rebuild what they showed, each under the pack files it ran under. The files of each pack version are kept in `state/pack_versions/`, stored when a command that writes the pack opens it and when it migrates, and `--trim-after` removes the versions neither the base nor a line past it names. Rounds whose version is missing or damaged there print their intents and rows and the `note` `not played again: the pack changed after this round`. When the pack files match but do not load, the rounds that ran under them print `not played again: the pack does not load` instead. When a round plays differently from the journal, it prints the rounds before that one, and that one as it played again when it finished playing, then the divergence, and exits 1. A `<from>` the journal does not hold, or one after `<to>`, is refused with `NOT_IN_SPEC`. Like `spook status`, it plays rounds it does not print, from the pack change before the first one it prints, and `--trim-after` bounds that.

## Game master

### No GM

You can run a session with no GM. Then nobody narrates and no model gets called. Speech goes on the tape without moving the clock, and each verb commits as its own round.

If a verb leaves every claimed PC busy, the clock runs on until they arrive.

### Model GM

`spook ai-gm` has a model be the GM. It doesn't start the host, so run `spook run` first.

It posts to `{SPOOK_GM_URL}/chat/completions` with four tools. Three are the GM's commands: `perceive`, `say` and `queue`, with the parameters `crates/protocol/schema/client.json` gives them. The fourth, `end_turn`, commits the queued verbs as one round: the AI GM sends `commit` for it.

Each turn is a loop. A player's speech, a queued verb or a round the model has not narrated starts it. The model calls tools, and each call goes to the host as it is. The host's reply comes back as that call's result, refusals included, so the model can look around first, try again after a refusal, and queue verbs for several NPCs before it ends the turn. After `end_turn` it gets the rolls and can say what happened. The turn ends when the model answers with no tool calls.

The engine still decides every effect. When the model stops without `end_turn`, the turn commits once every player who can act has queued a verb. A player can act when they hold a PC that is not busy, so the round never waits for a player mid-walk, and when every PC is busy it commits with an empty queue and the walk moves on. A player who can act and has not queued keeps the round open until they queue, release their PC or the model calls `end_turn`. The same check runs when `spook ai-gm` connects and when a player leaves. While no player holds a PC, nothing commits on its own. A commit that moved the world time starts a turn of its own, in which the model reads what came back and narrates it. A turn stops after 20 model calls and prints a `model call limit` warning. If a command goes out and its reply can't be read, `spook ai-gm` stops and names the command, because the host may have applied it. Start it again and it reads the host afresh.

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

If the provider refuses a call, stderr shows `model call returned <status>: <text>`. The text is the provider's error on one line, cut to 200 characters, with your key replaced by `[key]`. The AI GM follows no redirect, so `SPOOK_GM_URL` must name the endpoint itself.

Each model call is one `info` line in the `spook ai-gm` log file: the try count, the time it took and the tool call count, after the fields of its `gm_turn` and `chat` spans, which name the turn's cause, the model and, when the reply has them, its token counts. The `.spans.jsonl` file beside the log holds the same `chat` spans inside their `gm_turn` spans, one JSON line each. Those files are where spend data collects, with no setting to change. To send the spans to an OpenTelemetry viewer, set `OTEL_EXPORTER_OTLP_ENDPOINT`, for example to `http://localhost:4318`, and use `https://` for a collector on another machine ([Spans](STYLE-GUIDE.md#logs-and-output)).

`crates/spook/tests/integration/live_round.rs` runs one real round against whatever those variables point at. It's ignored by default. CI runs it as described in [Live AI CI](../CONTRIBUTING.md#live-ai-ci).

### Human GM

`spook gm` lets you play the same GM role. Run `spook run` first, then:

```sh
spook gm
```

Type `help` to see the GM commands. A line is a command the hello listed, then its arguments: `queue mira restock_lamp_oil`, `say as aldric Mind the counter.` (heard where Aldric stands), or a JSON object such as `say {"to": {"place": "docks_shop"}, "text": "..."}`. `spook gm --raw` prints each message as one JSON line instead.

`spook gm` and `spook ai-gm` connect to `/gm` on the game port and claim the GM role, so `--addr` points them. When either one's connection drops, it connects again and takes the GM role back with the token from its hello, as long as it comes back within five minutes. For those five minutes no other GM can take the role. If you started the host with `--addr 127.0.0.1:0`, the OS picks the port and the listening line tells you: pass `game` to `--addr`.

## Privacy

`spook ai-gm` sends game text to whatever server `SPOOK_GM_URL` names. There's no default. The key comes from `SPOOK_GM_KEY` in your environment and never lives in the pack.

Each call is one chat-completions POST. The body has the model name, `"stream": false`, the four tools and the turn's conversation so far.

The conversation starts with a system message that says how to be the GM, explains each key of the prompt and ends with the pack's `gm_brief` when it has one, then one user message, a bounded JSON prompt. The prompt holds the last 16 lines of speech and of text rules showed players that this process has handled, each with who heard it, the new player lines, the menu, the queued verbs and what each is aimed at, what started the turn (`cause`), every actor and where it is (`actors`), who the round waits for (`waiting_on`), the world time in ticks (`world_time`), and the last 8 commits this process has read (`recent_commits`). Then come the model's tool calls and the result of each, which its tool description explains: the actors, places and world it perceived, the speech, the queue replies and refusals, and after `end_turn` the rolls, their dice lines and the text rules showed players. The prompt and results keep only the fields the GM uses, so they drop intent ids, revision counters, the journal path and the changed keys that only count acts. The conversation lasts one turn. The next turn starts again from a new prompt.

The views are trimmed on purpose. Each holds the exits, the items lying in the place, what the viewer carries and wields, and what keeps it busy. A player's view is only a census of the place: it drops notes. An NPC's view keeps its notes.

A view does include the Markdown body of its place and of the viewer and each cast member it sees. Each body is cut at 800 characters.

The model can also perceive one place or the whole world, whatever any actor there can see. A place holds every exit and whether it is locked, the actors there, the items lying there, the meters the pack doesn't hide, the same Markdown bodies, and the place's `gm_notes` when the pack gives it some. The world holds the meters the pack doesn't hide and every place's name and exits, with no actors, bodies or items.

`spook ai-gm` never sends `save.yaml` or the tape file. Those stay on disk in the pack. A new `spook ai-gm` process starts fresh and remembers nothing from the last one.

Log files and levels are in the [style guide](STYLE-GUIDE.md#logs-and-output). Logs never carry game text, prompts or model reply text. `rmcp` at `debug` or `trace` is the exception, and it logs whole MCP messages.
