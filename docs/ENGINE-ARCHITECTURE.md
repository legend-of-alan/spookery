# Engine architecture

How `crates/engine` is layered, and the invariants that keep a round the one writer of world state.

## Engine layers

Each row is a layer. A module may import from its own row and from rows below it, never from a row above. `lib.rs` only re-exports. `testing.rs` only serves tests, so it is not a layer.

Modules in the same row are peers. Two peer groups import each other, which is a cycle inside the row, not a downward layer break:

- `session/`, `round/` and `replay.rs` import each other (`session/startup.rs` uses `replay`, `replay.rs` uses `round` and `session`, `round/verification.rs` uses `replay`).
- `game.rs` and `intent.rs` import each other (`game/entity/component/act.rs` uses `intent::Target`, `intent.rs` uses `game::Save`).

`ecs/`, `pack_defs/` and `hash.rs` import no other engine module, and not each other. `diagnostic.rs` imports only `pack_defs/`. `check.rs` imports `store/`, `loader/`, `diagnostic.rs` and `ecs/`. It does not import the live-path row.

```mermaid
flowchart TB
  subgraph runtime ["Run and check"]
    direction LR
    subgraph live ["Live path"]
      direction LR
      session["session/"] ~~~ round["round/"] ~~~ replay["replay.rs"]
    end
    subgraph packcheck ["Pack check"]
      check["check.rs"]
    end
    live ~~~ packcheck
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
      direction LR
      game["game.rs"] ~~~ intent["intent.rs"]
    end
    rulesg ~~~ state
  end
  subgraph base ["Foundation"]
    direction LR
    ecs["ecs/"] ~~~ pack_defs["pack_defs/"] ~~~ hash["hash.rs"]
  end
  runtime ~~~ data ~~~ gameplay ~~~ base
```

## Invariants

### One writer

A live `session` opens the pack and holds the world. World state changes only inside `round::run`, which plays the stages in `round/stages/` in this order: advance, pick, apply, end, triggers, then record. `record` runs `recipient_filter` and then commits. Stages write through the round's `ecs::Writer` over the session's `Save`. Nothing reaches disk until `store::commit_round` in `record`. A failed round is rolled back by `session::play_or_rollback`, clock included, because world time lives on the `Save`. The one exception is `session::migrate_pack`, which calls `store::commit_migrate` and does not play a round.

### Live and replay share the path

`replay.rs` walks the journal and rebuilds state. Each recorded round goes through `round::replay`, which runs the same stages on a lockless `Session` (no pack lock) and keeps the result in memory. `round/verification.rs` compares the rebuilt save to the recorded one, byte for byte. A new mechanic has to live on this path, or live play and `spook verify` diverge. Dice come from `round/dice.rs`, seeded from the world's seed and the round index, never from ambient randomness or the model.

### Versions

`store::RULES_REV` is stamped on every save and every journal round (`store/mod.rs`, `round/stages/record.rs`). `store::check_rules_rev` refuses a mismatch as `RULES_REV_MISMATCH` and never migrates it. Bump the constant only when the save or round format changes. After pack file edits, loading the save (`store/save.rs`) reports `PACK_REV_MISMATCH` until `session::migrate_pack` brings the save to the pack: it stores the new pack hash, builds the starting save again before round 1, gives a row to each entity that newly carries a meter, and records each despawn.

### Visibility

`rules/perceive.rs` builds the view one actor is shown. A note is included only when `Note::is_read_by` says the viewer may read it: it was left to that actor, or it lies in the place they stand. Hidden meters are left out of the view. `rules/visibility.rs` and `recipient_filter` decide which round lines and changes each seat receives. A change in these modules is a privacy change.
