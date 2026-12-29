# Game terms

Game terms for players and pack authors. Code and docs use these words in this sense. The [glossary](../GLOSSARY.md) lists the word each concept gets in code and docs, and the words not to substitute for it.


| Term | Meaning |
|---|---|
| **Spookery** | The project name. The library is `spookery`. The package and binary are `spook`. |
| **Pack** | A folder of text that is the world: its pack files and its current state. |
| **Claim** | A hold on a role. A player claims one player character, and the GM claims the GM role. |
| **`spook`** | The program that loads a pack. It is the only thing that writes the pack's state. |
| **Engine** | The code that decides what is legal, rolls attempts and decides what each player and the GM see. |
| **Tile** | One square of an area's grid, written `x,y`. An actor stands on one, and no two actors share one. |
| **Exit** | A way out of an area, one way, from one of its tiles to a tile of another area. It reads as its `name`, or else as the name of the area it goes to. A door is an exit with an `if`, open to whoever meets it. |
| **Tick** | The only unit of game time. The engine counts world time in ticks. A pack names its own cycles, such as a day or a tide, in `world/world.yaml`. Talking takes no ticks. Moving and acting do. Players and the GM see plain ticks. |
| **Speech** | One spoken line on the session tape. The command that writes it is `say`. Talking takes no ticks. |
| **Round** | One batch of work, in which queued intents are settled together. Its results are journaled, unless a player is present and it changed nothing but the clock. A round writes some ticks, but it is not a unit of time. |
| **Intent** | A queued verb or habit, from a player, the GM or the engine's scheduler. |
| **Effect** | A checked edit to the world, produced from an intent. |
| **Expression** | A number in a rule. An integer, dice such as `2d6` or `2d20kh1`, a meter read such as `self.might`, and `+`, `-`, `*`, `/`, `min`, and `max`. A condition's value does not roll dice. |
| **GM** | The storyteller role. `spook ai-gm` has a model of your choice play it, over `/gm` on the game port. |
| **Log** | A `tracing` event about what `spook` did, for an operator or developer. `spook run`, `spook ai-gm`, `spook agent-eval` and the `spook play` window write theirs to `logs/` under the directory they start in, and `spook run` and `spook agent-eval` name the file on stderr. `spook ai-gm` and `spook agent-eval` write their spans, one JSON line per GM turn and per model call, and for `spook agent-eval` per case and per trial, to a `.spans.jsonl` file beside their log. Other commands log to stderr. The journal and the tape are the game record. Neither is a log. |
