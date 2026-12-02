# Engine architecture

How `crates/engine` is layered, and the invariants that keep a round the one writer of world state.

## Engine layers

The run chain `migrate.rs` → `startup.rs` → `replay.rs` → `session/` → `round/` is closed, so a module in it calls only the next one down, never two down. The open stack is the save format (parse, emit, check, migration, in `store/save.rs`), then pack loading (`loader/`, `diagnostic.rs`), then Gameplay (`rules/`, `game.rs`, `intent.rs`), then Foundation (`ecs/`, `pack_defs/`, `hash.rs`). Any layer above may call any row of it directly, and a row never calls one above it. Storage I/O (`store/`: journal, writer, lock) is closed with one owner per job: `replay.rs` reads the journal, `session/` commits, and a lock goes with the I/O it guards. Entry points, the host and `migrate::pack`, take the `PackGuard`. A module may name a type from any lower layer by its real path, and never re-exports it up ([Layers](DESIGN-PRINCIPLES.md) in the design principles). A getter on a lower layer's value names the type and is not a call. `lib.rs` only re-exports. `testing.rs` only serves tests, so it is not a layer, and test modules such as `round/prop/` are exempt.

`migrate.rs` calls `startup.rs` for the tip. `startup.rs` calls `replay.rs` to open, replay, lock and read a session, and only reads its getters. `replay.rs` replays rounds through `session/`, and only `session/` imports `round/`. `check.rs` is a peer of `replay.rs`: it imports `store/`, `loader/`, `diagnostic.rs` and `ecs/`, and not `replay.rs`, `session/` or `round/`. `game.rs` imports `intent.rs` for the target and source a pending action keeps, and `intent.rs` imports no game state. `ecs/`, `pack_defs/` and `hash.rs` import no other engine module, and not each other. `loader/` imports `diagnostic.rs`, which imports only `pack_defs/`. Some modules still reach storage I/O beyond those owners, and they stay as they are for now: modules in the run chain, and `save::load` in `store/save.rs`, which reads the live records, the latest checkpoint ref and the round files from the journal, for `Session::open` and `check.rs`. The diagram draws only the owners.

```mermaid
flowchart TB
  entry["host and migrate::pack"]
  subgraph chain ["Run chain (closed)"]
    direction TB
    migrate["migrate.rs"] --> startup["startup.rs"]
    startup --> replay["replay.rs"]
    startup ~~~ check["check.rs"]
    replay --> session["session/"]
    session --> round["round/"]
  end
  subgraph storage ["Storage I/O (closed)"]
    store["store/: journal, writer, lock"]
  end
  subgraph stack ["Shared stack (open)"]
    direction TB
    fmt["Save format: parse, emit, check, migration"] --> load["Pack loading: loader/, diagnostic.rs"]
    load --> gp["Gameplay: rules/, game, intent"]
    gp --> fd["Foundation: ecs/, pack_defs/, hash"]
  end
  entry -->|takes PackGuard| store
  replay -->|reads journal| store
  session -->|commits| store
  store --> fmt
  chain -.->|may call any row| stack
  classDef open stroke-dasharray: 5 5
  class stack,fmt,load,gp,fd open
```

## Invariants

### One writer

A live `session` opens the pack and holds the world. World state changes only inside `Session::play_or_rollback`, which plays `round::run_stages`, the stages in `round/stages/` in this order: advance, pick, apply, end, triggers, then the record stage its caller passes: `record::run` live, `record::take_output` in `Session::replay_round`. `record::take_output` runs `recipient_filter`, and `record::run` takes that output and then commits. Stages write through the round's `ecs::Writer` over the session's `Save`. Nothing reaches disk until `store::commit_round` in `record`. A failed round is rolled back by `Session::play_or_rollback`, clock included, because world time lives on the `Save`. The exceptions are `migrate::pack`, which calls `store::commit_migrate`, and `Session::migrate`, which replays a migrate record. Neither plays a round.

### Live and replay share the path

`replay.rs` walks the journal and rebuilds state, and `startup.rs` opens a session at the journal tip that way. Each recorded round goes through `Session::replay_round`, which plays the same stages through `Session::play_or_rollback` on a lockless `Session` (no pack lock) and keeps the result in memory. `replay/verification.rs` compares the rebuilt save to the recorded one, byte for byte. A new mechanic has to live on this path, or live play and `spook verify` diverge. Dice come from `round/dice.rs`, seeded from the world's seed and the round index, never from ambient randomness or the model.

### Versions

`store::RULES_REV` is stamped on every save and every journal round (`store/mod.rs`, `round/stages/record.rs`). `store::check_rules_rev` refuses a mismatch as `RULES_REV_MISMATCH` and never migrates it. Bump the constant only when the save or round format changes. After pack file edits, loading the save (`store/save.rs`) reports `PACK_REV_MISMATCH` until `migrate::pack` (`migrate.rs`) brings the save to the pack: it stores the new pack hash, builds the starting save again before round 1, gives a row to each entity that newly carries a meter, and records each despawn.

### Visibility

`rules/perceive.rs` builds the view one actor is shown. A note is included only when `Note::is_read_by` says the viewer may read it: it was left to that actor, or it lies in the place they stand. Hidden meters are left out of the view. `rules/visibility.rs` and `recipient_filter` decide which round lines and changes each seat receives. A change in these modules is a privacy change.
