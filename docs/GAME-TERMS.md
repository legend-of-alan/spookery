# Game terms

Game terms for players and pack authors. Code and docs use these words in this sense. The [glossary](../GLOSSARY.md) lists the word each concept gets in code and docs, and the words not to substitute for it.


| Term | Meaning |
|---|---|
| **Spookery** | The project name. The library is `spookery`. The package and binary are `spook`. |
| **Pack** | A folder of text that is the world: its pack files and its current state. |
| **Claim** | A hold on a role. A player claims one player character, and the GM claims the GM role. |
| **`spook`** | The program that loads a pack. It is the only thing that writes the pack's state. |
| **Engine** | The code that decides what is legal, rolls attempts and decides what each player and the GM see. |
| **Path** | A way from one place to another, one-way or both, in `world/map.yaml`. It is an entity, `path:<id>`, whose id is its `id`, or else its two place ids joined by a dot, and a door is a path's `open` flag. |
| **Exit** | A path as seen from a place it leaves. It reads as its path's `name`, or else as the name of the place it goes to. |
| **Tick** | The only unit of game time. The engine counts world time in ticks. A pack names its own cycles, such as a day or a tide, in `world/world.yaml`. Talking takes no ticks. Moving and acting do. Players and the GM see plain ticks. |
| **Speech** | One spoken line on the session tape. The command that writes it is `say`. Talking takes no ticks. |
| **Round** | One batch of work, in which queued intents are settled together and the results are journaled. A round writes some ticks, but it is not a unit of time. |
| **Intent** | A queued verb or habit, from a player, the GM or the engine's scheduler. |
| **Effect** | A checked edit to the world, produced from an intent. |
| **Expression** | A number in a rule. An integer, dice such as `2d6` or `2d20kh1`, a meter read such as `self.might`, and `+`, `-`, `*`, `/`, `min`, and `max`. A condition's value does not roll dice. |
| **GM** | The storyteller role. Usually an agent that talks to the MCP endpoint. `spook ai-gm` is the built-in model GM. |
| **Log** | A `tracing` event about what `spook` did, for an operator or developer. `spook run`, `spook ai-gm`, `spook agent-eval` and the `spook play` window write theirs to `logs/` under the directory they start in, and `spook run` and `spook agent-eval` name the file on stderr. `spook ai-gm` and `spook agent-eval` write their spans, one JSON line per GM turn and per model call, and for `spook agent-eval` per case and per trial, to a `.spans.jsonl` file beside their log. Other commands log to stderr. The journal and the tape are the game record. Neither is a log. |
