---
name: author-pack
description: >
  Edit a Spookery pack and check it with spook check --json. Use when
  asked to author a pack, add a verb, meter, attempt, habit, equipment or asset, or make
  a pack pass spook check.
---

# Author a pack

`spook check` is the source of truth for file formats. This skill does not list keys. Unknown keys are rejected, so let check tell you what is wrong.

## Start

- New pack: `spook new <dir>`. To change an existing pack, copy it first and edit the copy.
- Leave `tests/packs/docks` as it is. `spook run` writes `state/` into the pack you pass.
- File shapes: `docs/pack-reference.md`. `spook check` reports any unknown or missing key. Walkthrough: `docs/first-pack.md`. Behaviour: `docs/engine-guarantees.md`.

## The loop

1. Edit the copy.
2. Run `spook check --json <pack>`. stdout is one JSON array. Each object has `file`, `line`, `column`, `path`, `code`, `message`, and `hint`.
3. Fix each object. Follow its `hint` and use `code`. The message text may change.
4. Repeat until stdout is `[]` and the exit code is 0.
5. Run `spook status <pack>` to print the host digest.

## What check cannot teach

- `state/save.yaml` is the save. Don't hand-edit its keys. `pack_rev` in it is a hash of `pack.yaml` and the `.yaml` files in `world/`, `cast/`, `rules/` and `story/`, and only `spook migrate <pack>` stores a new one.
- After you edit `pack.yaml` or a `.yaml` file under `world/`, `cast/`, `rules/` or `story/`, check reports `PACK_REV_MISMATCH` until you run `spook migrate <pack>`, then check again. Migrate does not fix a shape error.
- Every pack file is YAML. An area's prose is its `description`, and an item's or a cast member's is `examine_text`, each written as a block after `|`.
- Every area has a `grid` of tiles, and a `size` alone is flat, open ground. `grid.tiles` paints elevation, collision layers and tags, and a later rect replaces an earlier one. Every cast member starts on a `position`, and everything on a floor lies on a `tile`.
- An area lists its own `exits`, each on a tile and each one way, so write the way back in the other area. An exit's `if` is read live for the actor who takes it. A door that stays open for everyone reads a flag on the world or the area.
- Players step with a `move` verb (`target: tile`, `move: { to: target }`) and leave from the exit's tile with `travel` (`target: exit`, `move: { via: target }`). Without both, they cannot get around. Two exits of an area on one tile are fine.
- Each round an NPC runs the habit whose `factors` add up highest among those whose `if` holds, also beside a player. Give every NPC a habit with no `if`, such as `do: []`, and score the others above it. When none can run, or two tie for the top, beside a player, the GM is told, which costs a model GM a turn.
- `tile_tag`, `within` and `line_clear` are the conditions that read the grid.
- Equipment is an item with an `equipment_slot`: `legs`, `body`, `head`, `weapon` or `accessory`. A pack cannot add a slot. Without rules that use `equip` and `unequip`, no player can equip it.
- Every area needs a `mesh`, a `.glb` file beside it, and every actor a sprite sheet in `assets/manifest.yaml`. Portraits are optional, and so is a sprite sheet for equipment in any slot but `accessory`, which is never drawn. A new area or actor can start with a copy of a placeholder from `spook new`. Check reads only the header of each asset file, so look at an image yourself. Changing an asset needs no migrate.
- `gm_brief` in `pack.yaml` is the pack's tone, narrative style and story goal only, not how the GM uses its tools. `gm_notes` in an area file is 2 or 3 sentences of staging only the GM reads. The full rules are in `docs/pack-reference.md`.

## Worked example

On a copy of `tests/packs/docks`, append this rule to the `rules` list in `rules/verbs.yaml`:

```yaml
  - id: scan_the_street
    when:
      verb: scan_the_street
    do: []
```

Check reports `PACK_REV_MISMATCH`. Run `spook migrate <pack>`, then `spook check --json <pack>`. stdout is `[]`.
