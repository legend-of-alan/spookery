# Engine architecture

How `crates/engine` is layered, and the invariants that keep a round the one writer of world state.

## Engine layers

This file holds the only list of the engine's modules by layer. [Layers](DESIGN-PRINCIPLES.md) in the design principles holds the rule.

Each row is a layer. Upward edges and cycles are banned everywhere. A closed layer can't be skipped. An open layer is one a caller above may pass through to reach the layer below it.

- **Entry points:** the host, `migrate.rs` and `check.rs` are clients above the run chain. Ones that write take the `PackGuard`, and read-only ones take a read lock or none.
- **Run chain (closed):** `startup.rs` → `replay.rs` → `session/` and `verifier.rs` → `round/`. A module in it calls the next one down. `verifier.rs` sits beside `session/`: `replay.rs` builds a verification, and it plays rounds on its own copy of the save, never the live world. Skipping a step is forbidden on the paths that keep a single writer: the live world reaches `round/` only through `session/`, and storage only through its owners.
- **Storage I/O (owned):** `store/` (journal I/O with its refs and tip, save file, writer, lock, tape, recovery, durability) sits beside the run chain, not in a row, so nothing passes through it. It has one owner per job, and a lock goes with the I/O it guards.
- **Open rows, top to bottom:** the save and journal format (`format/`: `save` parse, emit, check and migration, `records`, `rows`, `line`, `bundle`, the ref files and shapes, `format::JournalError` and `format::RULES_REV`), then pack loading (`loader/`, `diagnostic.rs`), then Gameplay (`rules/` over `game.rs` over `intent.rs`), then Foundation (`ecs/`, `pack_defs/`, `hash.rs`). An open row never calls up. Open rows do no I/O and take facts as arguments.

A module names a type from any lower layer by its real path. A read-only getter on a lower type counts as naming it, and a method that changes state or does I/O is a call. A module never re-exports a type up. Only `lib.rs` re-exports, for the public API. `testing.rs` and test modules such as `round/prop/` are exempt.

```mermaid
block-beta
  columns 4
  entry["Entry points: host / transport/, migrate, check.rs"]:3 space
  chain["Run chain (closed): startup → replay → session, verifier → round"]:3 store["Storage I/O (owned): journal, save file, writer, lock, tape, recovery"]
  fmt["Save and journal format (open): format/ parse, emit, check, migration, records, rows, line, bundle, ref files, JournalError, RULES_REV"]:4
  load["Pack loading (open): loader/, diagnostic"]:4
  play["Gameplay (open): rules → game → intent"]:4
  found["Foundation (open): ecs/, pack_defs/, hash"]:4
  style fmt stroke-dasharray: 5 5
  style load stroke-dasharray: 5 5
  style play stroke-dasharray: 5 5
  style found stroke-dasharray: 5 5
```

- `replay` folds the journal's rows, opens a session on the checked save or at the journal tip, reads the digest and builds the verification. It holds the public read-only entry points `peek` and `peek_digest`, which take the read lock. `startup` pairs each of its reads with the `session` write that repairs `state/`.
- `store::save_file` reads the save with the journal facts and the pack hash.
- `verifier` plays recorded rounds again and compares them.
- `session` commits, and writes `save.yaml` and the latest checkpoint for `startup`.
- Entry points that write take the `PackGuard`.

Some modules still reach storage I/O or do I/O in an open row, and they stay as they are for now: `migrate.rs` reads the journal and the save file itself. `format::save::check_file` does no I/O: `store::save_file::read` reads the save, the journal facts and the pack hash it checks against. Issue #888 audits these leaks, issue #889 the re-exports and issue #890 the lock and recovery cycle, all out of scope here.

## Invariants

### One writer

A live `session` opens the pack and holds the world. World state changes only inside `round::play`, which plays the stages in `round/stages/` in this order: advance, pick, apply, end, triggers, then the record stage its caller passes. `Session::commit_round` passes a stage that takes the output and the record from `record::run` and commits the record through `store::commit_round`, and verification passes its own on its own copy of the save. Stages write through the round's `ecs::Writer` over the `Save`. A failed round is rolled back by `round::play`, clock included, because world time lives on the `Save`. A round's rows wait in the session's pending line until it holds `commit_every` rounds, a checkpoint is due or the session closes. The exception is `migrate::pack`, which runs `format::save::migration::run` and commits through `session::commit_migrate`. It plays no round.

### Live play and verification share the path

`replay.rs` folds the journal by its rows, and `startup.rs` opens a session at the journal tip that way, through `replay::open_tip`. Folding runs no rule. `verifier.rs` plays each recorded round again through `round::play`, the same stages live play runs, and compares the hash of what it showed and its line's rows with the journal. A new mechanic has to live on this path, or verification fails. Dice come from `round/dice.rs`, seeded from the world's seed and the round index, never from ambient randomness or the model.

### Versions

Every save carries `format::RULES_REV` (`format.rs`), and `line::encode` (`format/line.rs`) stamps it at the start of every journal bundle. `format::check_rules_rev` refuses a mismatch as `RULES_REV_MISMATCH` and never migrates it. A journal in an older line format is refused as `JOURNAL_DIVERGED`, because its lines hold fields the format does not know. Bump the constant only when the save or journal format changes. After pack file edits, loading the save (`format/save.rs`) reports `PACK_REV_MISMATCH` until `migrate::pack` (`migrate.rs`) brings the save to the pack: it stores the new pack hash, builds the starting save again before round 1, gives a row to each entity that newly carries a meter, and commits the rows it changed as one line.

### Visibility

`rules/perceive.rs` builds the view one actor is shown. A note is included only when `Note::is_read_by` says the viewer may read it: it was left to that actor, or it lies in the place they stand. Hidden meters are left out of the view. `rules/visibility.rs` and `recipient_filter` decide which round lines and changes each seat receives. A change in these modules is a privacy change.
