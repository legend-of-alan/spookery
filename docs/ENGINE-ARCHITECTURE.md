# Engine architecture

How `crates/engine` is layered, and the invariants that keep a round the one writer of world state.

## Engine layers

Each row is a layer. A module may import from its own row and from rows below it, never from a row above. Calls go only one layer down, while a type may be named by its real path from any lower layer and is never re-exported to pass it up ([Layers](DESIGN-PRINCIPLES.md) in the design principles). `lib.rs` only re-exports. `testing.rs` only serves tests, so it is not a layer.

Modules in the same row are peers. `loader/` imports `diagnostic.rs`, and no other two peers import each other. The run chain is `migrate.rs` → `startup.rs` → `replay.rs` → `session/` → `round/`. `migrate.rs` calls `startup.rs` for the tip, `startup.rs` calls `replay.rs` to open, replay, lock and read a session and only reads its getters, `replay.rs` replays rounds through `session/`, and only `session/` imports `round/`. Test modules such as `round/prop/` are exempt, as `testing.rs` is. `game.rs` imports `intent.rs` for the target and source a pending action keeps, and `intent.rs` imports no game state.

`ecs/`, `pack_defs/` and `hash.rs` import no other engine module, and not each other. `diagnostic.rs` imports only `pack_defs/`. `check.rs` imports `store/`, `loader/`, `diagnostic.rs` and `ecs/`. It does not import `replay.rs`, `session/` or `round/`.

```mermaid
flowchart TB
  subgraph runtime ["Run and check"]
    direction TB
    subgraph migrating ["Migrate"]
      migrate["migrate.rs"]
    end
    subgraph starting ["Startup"]
      startup["startup.rs"]
    end
    subgraph replaying ["Replay and pack check"]
      direction LR
      replay["replay.rs"] ~~~ check["check.rs"]
    end
    subgraph sess ["Session"]
      session["session/"]
    end
    subgraph rnd ["Round"]
      round["round/"]
    end
    migrating ~~~ starting ~~~ replaying ~~~ sess ~~~ rnd
  end
  subgraph data ["Saves and packs"]
    direction TB
    subgraph storage ["Storage"]
      store["store/"]
    end
    subgraph loading ["Pack loading"]
      direction LR
      loader["loader/"] ~~~ diagnostic["diagnostic.rs"]
    end
    storage ~~~ loading
  end
  subgraph gameplay ["Gameplay"]
    direction TB
    subgraph rulesg ["Rules"]
      rules["rules/"]
    end
    subgraph state ["Game state"]
      game["game.rs"]
    end
    subgraph intents ["Intent"]
      intent["intent.rs"]
    end
    rulesg ~~~ state ~~~ intents
  end
  subgraph base ["Foundation"]
    direction LR
    ecs["ecs/"] ~~~ pack_defs["pack_defs/"] ~~~ hash["hash.rs"]
  end
  runtime ~~~ data ~~~ gameplay ~~~ base
```

## Invariants

### One writer

A live `session` opens the pack and holds the world. World state changes only inside `Session::play_or_rollback`, which plays `round::run_stages`, the stages in `round/stages/` in this order: advance, pick, apply, end, triggers, then the record stage its caller passes: `record::run` live, `record::take_output` in `Session::replay_round`. `record::take_output` runs `recipient_filter`, and `record::run` takes that output and then commits. Stages write through the round's `ecs::Writer` over the session's `Save`. Nothing reaches disk until `store::commit_round` in `record`. A failed round is rolled back by `Session::play_or_rollback`, clock included, because world time lives on the `Save`. The exceptions are `migrate::migrate_pack`, which calls `store::commit_migrate`, and `Session::migrate`, which replays a migrate record. Neither plays a round.

### Live and replay share the path

`replay.rs` walks the journal and rebuilds state, and `startup.rs` opens a session at the journal tip that way. Each recorded round goes through `Session::replay_round`, which plays the same stages through `Session::play_or_rollback` on a lockless `Session` (no pack lock) and keeps the result in memory. `replay/verification.rs` compares the rebuilt save to the recorded one, byte for byte. A new mechanic has to live on this path, or live play and `spook verify` diverge. Dice come from `round/dice.rs`, seeded from the world's seed and the round index, never from ambient randomness or the model.

### Versions

`store::RULES_REV` is stamped on every save and every journal round (`store/mod.rs`, `round/stages/record.rs`). `store::check_rules_rev` refuses a mismatch as `RULES_REV_MISMATCH` and never migrates it. Bump the constant only when the save or round format changes. After pack file edits, loading the save (`store/save.rs`) reports `PACK_REV_MISMATCH` until `migrate::migrate_pack` (`migrate.rs`) brings the save to the pack: it stores the new pack hash, builds the starting save again before round 1, gives a row to each entity that newly carries a meter, and records each despawn.

### Visibility

`rules/perceive.rs` builds the view one actor is shown. A note is included only when `Note::is_read_by` says the viewer may read it: it was left to that actor, or it lies in the place they stand. Hidden meters are left out of the view. `rules/visibility.rs` and `recipient_filter` decide which round lines and changes each seat receives. A change in these modules is a privacy change.
