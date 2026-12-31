# Engine architecture

How `crates/engine` is layered, and the invariants that keep a round the one writer of world state.

## Engine layers

This file holds the only list of the engine's modules by layer. [Layers](DESIGN-PRINCIPLES.md) in the design principles holds the rule.

Each row is a layer. Upward edges and cycles are banned everywhere. A closed layer can't be skipped. An open layer is one a caller above may pass through to reach the layer below it.

- **Entry points:** the host, `migrate.rs` and `check.rs` are clients above the run chain. Ones that write take the `PackGuard`, and read-only ones take a read lock or none.
- **Run chain (closed):** `startup.rs`, `fork.rs` and `verification::{journal, stretch, trace}` → `session/` and `verification::rounds` → `round/`. A module in it calls the next one down. `verification::rounds` sits beside `session/`: `verification::stretch` builds a verification from facts `startup` passes in, and `verification::rounds` plays its rounds on its own copy of the save, never the live world. Skipping a step is forbidden on the paths that keep a single writer: the live world reaches `round/` only through `session/`, and storage only through its owners.
- **Storage I/O (owned):** the I/O modules of `storage/` (`storage::bundle` with its tip and `storage::bundle::refs`, which reads the ref files, `storage::save::file`, writer, lock, lock_guard, tape, recovery, retention, pack_versions, durability) sit beside the run chain, not in a row, so nothing passes through them. Each job has one owner, and a lock goes with the I/O it guards.
- **Open rows, top to bottom:** the save and journal types, which do no I/O: `storage::journal` (`line`, a line's stored `encoding`, a bundle's bytes in `compression`, the ref shapes and their file names, `journal::Error`, and `storage::journal::divergence`, what a verification did not play the same way again) over `storage::save` (parse, emit, `diff`, `reconciliation` and `save::RULES_REV`), so `journal` imports `save` and never the reverse. Then pack loading (`loader/`, `diagnostic.rs`), then Gameplay (`rules/` over `game.rs` over `intent.rs`), then Foundation (`game/ecs/`, `game/pack_defs/`, `hash.rs`). `game.rs` declares `game/ecs/` and `game/pack_defs/`, and they stay Foundation: they never import `game.rs` or its other children, so a row above names them through `game` without calling up. An open row never calls up. Open rows do no I/O and take facts as arguments.

A module names a type from any lower layer by its real path. A read-only getter on a lower type counts as naming it, and a method that changes state or does I/O is a call. A module never re-exports a type up. Only `lib.rs` re-exports, for the public API. `testing.rs` and test modules such as `round/prop/` are exempt.

```mermaid
block-beta
  columns 4
  entry["Entry points: host, migrate, check.rs"]:3 space
  chain["Run chain (closed): startup, fork, verification → session, verification::rounds → round"]:3 store["Storage I/O (owned): storage::bundle, save::file, writer, lock, lock_guard, tape, recovery, retention, pack_versions"]
  fmt["Save and journal types (open): storage::journal over storage::save"]:4
  load["Pack loading (open): loader/, diagnostic"]:4
  play["Gameplay (open): rules → game → intent"]:4
  found["Foundation (open): game/ecs/, game/pack_defs/, hash"]:4
  style fmt stroke-dasharray: 5 5
  style load stroke-dasharray: 5 5
  style play stroke-dasharray: 5 5
  style found stroke-dasharray: 5 5
```

- `loader::assets` reads the asset manifest and `loader::lint::assets` checks it against each file's header. `check.rs` calls it, and so does the host once before it serves. No round, save, journal or replay path reads an asset.
- `startup` opens a session on the checked save or at the journal tip, reads the digest, and builds, runs and records a live verification for resume, close and the host's checkpoints. It holds the public read-only entry points `peek` and `peek_digest`, which take the read lock. Each read that repairs `state/` (`load_tip`, `load_tip_unchecked`) is paired with the `session` write that does it, and `load_tip` also stores the tip's pack version through `session`.
- `storage::recovery` repairs what a crash left when a writer takes the pack lock, and puts a lost `save.yaml` back from the journal. `verification::journal` asks it whether the next writer would replace a `save.yaml` that differs from the latest checkpoint.
- `fork` is `spook fork`. It reads the journal and its base under the read lock, puts the rows in up to the round asked for with `line::apply_journal`, and returns the pack's files and that save as bytes. The caller writes them.
- `startup::save_file` reads the save through `storage::save::file`, with the journal facts and the pack hash, and checks it against the pack.
- `storage::journal::line` puts lines in again by their rows (`Line::apply`, `line::apply_journal`), and stops with a `divergence::Error`.
- `storage::retention` trims whole closed bundles inside the writer's checkpoint commit and makes a checkpoint the base.
- `storage::pack_versions` stores, reads and removes the pack versions the journal ran under. `startup::load_tip`, through `session`, and the writer's `commit_migrate` store one, and a trim removes the ones neither the base nor a line past it names.
- `verification::trace` is `spook trace`. It reads the journal, its base, the stretches under each `pack_rev` and their stored pack versions under the read lock, drops it, plays each stretch with `verification::rounds`, and returns the lines of output.
- `verification::journal` is `spook verify`, which holds the read lock for the whole run, `verification::stretch` finds the lines a verification plays again, and `verification::rounds` plays recorded rounds again and compares them.
- `session` commits, and writes `save.yaml` and the latest checkpoint for `startup`.
- Entry points that write take the `PackGuard`.

Some modules still reach storage I/O or do I/O in an open row, and they stay as they are for now: `loader/` reads the pack's own files, and `migrate.rs` reads the journal and a checkpoint itself.

## Invariants

### One writer

A live `session` opens the pack and holds the world. World state changes only inside `round::run`, except that the clock moves past empty ticks (`advance::skip_empty_ticks`) when verification replays them, and goes back to the last journaled round when a session closes. `round::run` runs the stages in `round/stages/` in this order: advance, pick, start, end, triggers, then the record stage its caller passes. `Session::run_round_at` passes a stage that takes the output and the round from `record::run` and commits the round through `storage::writer::commit_round`, and verification passes its own on its own copy of the save. Stages write through the round's `ecs::Writer` over the `Save`. A failed round is rolled back by `round::run`, clock included, because world time lives on the `Save`. An empty tick, a round with a player present that changed nothing but the clock, moves the clock and `round_index` in memory and reaches no storage. `rules/habits.rs` scores the NPCs' habits in the pick stage, and the choices they leave open go out on `round::Output`, also after an empty tick, for the host to time and send. Another round's rows wait in the session's pending line until it holds `commit_every` rounds, a checkpoint is due or the session closes. `migrate::pack` also changes the save outside a round: it runs `migration::run` (`migrate/migration.rs`) and commits through `session::commit_migrate`. It commits no round.

### Live play and verification share the path

`storage::journal::line` folds the journal by its rows, and `startup.rs` opens a session at the journal tip that way. Folding runs no rule. `verification::rounds` plays each recorded round again through `round::run`, the same stages live play runs, and compares the hash of what it showed and its line's rows with the journal. A new mechanic has to live on this path, or verification fails. Dice come from `round/dice.rs`, seeded from the world's seed and the round index, never from ambient randomness or the model.

### Versions

Every save carries `save::RULES_REV` (`storage/save.rs`), and `encoding::encode` (`storage/journal/encoding.rs`) stamps it at the start of every journal bundle. `save::check_rules_rev` refuses a mismatch as `RULES_REV_MISMATCH` and never migrates it. Bump the constant only when the save or journal format changes. After pack file edits, checking the save (`startup/save_file.rs`) reports `PACK_REV_MISMATCH` until `migrate::pack` (`migrate.rs`) brings the save to the pack: it stores the new pack hash, builds the starting save again before round 1, gives a row to each entity that newly carries a meter, and commits the rows it changed as one line.

### Visibility

`rules/view.rs` builds the view one actor is shown, and `rules/view/text.rs` builds the text a player reads in it: the area name and prose, the busy line, help and the map. A note is included only when `Note::is_read_by` says the viewer may read it: it was left to that actor, or it lies in the area they stand in. Hidden meters are left out of the view. `rules/view/visibility.rs` and `recipient_filter` decide which round lines and changes each player and the GM receive. The area and world scopes in `rules/view.rs` show the GM every exit, revealed or not, and only a GM's `perceive` reaches them. A change in these modules is a privacy change.
