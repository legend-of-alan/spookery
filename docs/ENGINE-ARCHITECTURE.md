# Engine architecture

How `crates/engine` is layered, and the rules that keep a round the one writer of world state.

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

## Engine

- **One writer.** State changes only inside a round, which `round.rs` runs as the stages in `round/stages/`: advance, pick, apply, end, triggers, recipient_filter, record. Stages write the session's world under the round's open transaction, and nothing reaches disk until `record` commits. A round that fails rolls the world back, clock included. The one exception is `spook migrate`.
- **Live and replay share the path.** `replay.rs` runs the same stages on a lockless session, and `round/verification.rs` compares the result byte for byte. Keep a new mechanic inside this path. Dice come from `round/dice.rs`, never from ambient randomness or the model.
- **Versions.** `store::RULES_REV` is stamped on every save and round, and a mismatch is refused, never migrated. Bump it only when the save or round format changes. After pack file edits, `spook check` reports `PACK_REV_MISMATCH` until `spook migrate`.
- **Visibility.** `rules/perceive.rs` and `rules/visibility.rs` decide what each viewer sees. Treat any change there as a privacy change.
