# Engine architecture

How `crates/engine` is layered, and the invariants that keep a round the one writer of world state.

## Engine layers

This file holds the only list of the engine's modules by layer. [Layers](DESIGN-PRINCIPLES.md) in the design principles holds the rule. Issue #864's `checker` will change the run chain rows.

Each row is a layer. Upward edges and cycles are banned everywhere. A closed layer can't be skipped. An open layer is one a caller above may pass through to reach the layer below it.

- **Entry points:** the host, `migrate.rs` and `check.rs` are clients above the run chain. Ones that write take the `PackGuard`, and read-only ones take a read lock or none.
- **Run chain (closed):** `startup.rs` → `replay.rs` → `session/` → `round/`. A module in it calls the next one down. Skipping a step is forbidden on the paths that keep a single writer: `round/` is reached only through `session/`, and storage only through its owners.
- **Storage I/O (owned):** `store/` (journal, writer, lock, tape, recovery, durability) sits beside the run chain, not in a row, so nothing passes through it. It has one owner per job, and a lock goes with the I/O it guards.
- **Open rows, top to bottom:** the save and journal format (`store/save.rs` parse, emit, check and migration, `store/records.rs` and `store::RULES_REV`), then pack loading (`loader/`, `diagnostic.rs`), then Gameplay (`rules/` over `game.rs` over `intent.rs`), then Foundation (`ecs/`, `pack_defs/`, `hash.rs`). An open row never calls up. Open rows do no I/O and take facts as arguments.

A module names a type from any lower layer by its real path. A read-only getter on a lower type counts as naming it, and a method that changes state or does I/O is a call. A module never re-exports a type up. Only `lib.rs` re-exports, for the public API. `testing.rs` and test modules such as `round/prop/` are exempt.

```mermaid
block-beta
  columns 4
  entry["Entry points: host / transport/, migrate, check.rs"]:3 space
  chain["Run chain (closed): startup → replay → session → round"]:3 store["Storage I/O (owned): journal, writer, lock, tape, recovery"]
  fmt["Save and journal format (open): parse, emit, check, migration, records, RULES_REV"]:4
  load["Pack loading (open): loader/, diagnostic"]:4
  play["Gameplay (open): rules → game → intent"]:4
  found["Foundation (open): ecs/, pack_defs/, hash"]:4
  style fmt stroke-dasharray: 5 5
  style load stroke-dasharray: 5 5
  style play stroke-dasharray: 5 5
  style found stroke-dasharray: 5 5
```

- `replay` folds the journal and reads the digest.
- `session` commits.
- Entry points that write take the `PackGuard`.

Some modules still reach storage I/O or do I/O in an open row, and they stay as they are for now: modules in the run chain, and `save::load` in `store/save.rs`, which reads the live records and the latest checkpoint ref from the journal for `Session::open` and `check.rs`. Issue #888 audits these leaks, issue #889 the re-exports and issue #890 the lock and recovery cycle, all out of scope here.

## Invariants

### One writer

A live `session` opens the pack and holds the world. World state changes only inside `Session::play_or_rollback`, which plays `round::run_stages`, the stages in `round/stages/` in this order: advance, pick, apply, end, triggers, then the record stage its caller passes: `record::run` live, `record::take_output` in `Session::replay_round`. `record::take_output` runs `recipient_filter`, and `record::run` takes that output and then commits. Stages write through the round's `ecs::Writer` over the session's `Save`. Nothing reaches disk until `store::commit_round` in `record`. A failed round is rolled back by `Session::play_or_rollback`, clock included, because world time lives on the `Save`. The exceptions are `migrate::pack`, which calls `store::commit_migrate`, and `Session::migrate`, which replays a migrate record. Neither plays a round.

### Live and replay share the path

`replay.rs` walks the journal and rebuilds state, and `startup.rs` opens a session at the journal tip that way. Each recorded round goes through `Session::replay_round`, which plays the same stages through `Session::play_or_rollback` on a lockless `Session` (no pack lock) and keeps the result in memory. `replay/verification.rs` compares the rebuilt save to the recorded one, byte for byte. A new mechanic has to live on this path, or live play and `spook verify` diverge. Dice come from `round/dice.rs`, seeded from the world's seed and the round index, never from ambient randomness or the model.

### Versions

`store::RULES_REV` is stamped on every save and every journal round (`store/mod.rs`, `round/stages/record.rs`). `store::check_rules_rev` refuses a mismatch as `RULES_REV_MISMATCH` and never migrates it. Bump the constant only when the save or round format changes. After pack file edits, loading the save (`store/save.rs`) reports `PACK_REV_MISMATCH` until `migrate::pack` (`migrate.rs`) brings the save to the pack: it stores the new pack hash, builds the starting save again before round 1, gives a row to each entity that newly carries a meter, and records each despawn.

### Visibility

`rules/perceive.rs` builds the view one actor is shown. A note is included only when `Note::is_read_by` says the viewer may read it: it was left to that actor, or it lies in the place they stand. Hidden meters are left out of the view. `rules/visibility.rs` and `recipient_filter` decide which round lines and changes each seat receives. A change in these modules is a privacy change.
