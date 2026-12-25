# Write your first pack

`spook new <dir>` writes a small pack and prints the next three commands. This page edits that pack. Each change is a fenced block to apply in order. Its opening fence line names the file and whether to create it, append to it, or insert before the line its `anchor` names. A larger example is `packs/demo-d20`, a short demo with a fight, a locked gate, a daylight clock and two losses. Field reference: [Pack reference](pack-reference.md).

## Start

```sh
spook new /tmp/mypack
```

The pack is a waystation with two places, so travel has somewhere to go.

- `yard` and `lane` are the places. `world/map.yaml` joins them with one path, `yard <-> lane`, which gives each its exit to the other.
- `ada` is the PC. The cast file `cast/pc-ada.yaml` has `control_type: pc` and `place: yard`, where `ada` starts, and `state/save.yaml` has `ada` spawned there. A player claims `ada` to play her.
- `keeper` is an NPC who starts in the lane, as `place: lane` in `cast/keeper.yaml` says. One habit, `tend_the_yard`, runs while no PC is claimed and sets the flag `tended`.
- `assets/manifest.yaml` names the sprite sheet a graphics client draws each actor with. Every actor needs one, so a cast member you add gets a row there too.

`rules/meters.yaml` defines the meter the attempt uses:

```yaml
schema: meters
meters:
  - id: nerve
    base: 1
    min: 0
    base_cap: 100
    max: 110
```

`min` is the floor, `base_cap` is the trained cap, and `max` is as high as current can go. `base` is the base a spawned actor's row starts at. Current is base plus offset, and it is not a field in the save.

`rules/verbs.yaml` has `wait`, `travel`, and `steady`. `wait` is a yield: `do: []` and no success, partial, or miss list. `travel` follows an exit of the current place: `travel lane` uses the exit `lane`. `steady` rolls `2d6 + self.nerve`: two six-sided dice plus the nerve meter of the actor who steadies. `tend_the_yard` is a habit rule on `cast/keeper.yaml`, with `when: habit`.

The starter has no `world/world.yaml`, so its game time runs at the defaults and the host still wakes with no PC claimed. [`world/world.yaml`](pack-reference.md) sets how game time runs and names the pack's cycles.

`state/save.yaml` is the save. `state_rev` starts at 0. `pack_rev` is the hash of `pack.yaml` and the `.yaml` files in `world/`, `cast/`, `rules/` and `story/`. `spook new` computes it. Leave that line for `spook migrate` when the pack files change. `entity_ids` lists everything that exists. Before the first round, migrate builds the save again from the pack files, so change those and not the save.

## Add a place

A place is a file under `world/places/`. `description` is what everyone in the place reads. `name` is the name they see. Without one they see the id. `scene` is the file beside it that a graphics client draws the place with.

```yaml path=world/places/porch.yaml mode=create
schema: place
id: porch
name: Porch
scene: porch.glb
description: |
  The porch faces the yard. The porch is dry.
```

Every place needs a scene, and `spook new` wrote a placeholder for each of its own. Copy one until you have art:

```sh
cp /tmp/mypack/world/places/yard.glb /tmp/mypack/world/places/porch.glb
```

The porch needs a path to the yard, or `spook check` warns that the porch cannot be reached. One two-way line in `world/map.yaml` gives the yard an exit to the porch and the porch an exit back to the yard.

```yaml path=world/map.yaml mode=append
  - path: yard <-> porch
```

`travel porch` follows the exit `porch`. A place with no path from any PC's `place` is a warning from `spook check`.

## Add a player verb

Append a yield to `rules/verbs.yaml`. A yield commits a round and changes no numbers.

```yaml path=rules/verbs.yaml mode=append
  - id: listen
    when:
      verb: listen
    do: []
```

`say` is speech, not a rule. Do not add a rule named `say`.

## Add an attempt with partial_at

`partial_at` is an absolute total, strictly below `success_at`. The rule needs `attempt` and a `partial` list. A total at or above `success_at` takes `success`. A total at or above `partial_at` and below `success_at` takes `partial`. A lower total is a miss. This rule rolls the same `2d6 + self.nerve` as `steady`. `success_at` is 8 and `partial_at` is 4, so the total can land in either band. Append it to `rules/verbs.yaml` too.

```yaml path=rules/verbs.yaml mode=append
  - id: press
    when:
      verb: press
    attempt:
      total: 2d6 + self.nerve
      success_at: 8
      partial_at: 4
    success:
      - note:
          id: note_press
          to:
            - ada
          text: The press holds.
    partial:
      - note:
          id: note_press_part
          to:
            - ada
          text: The press slips.
```

## Give the NPC a second habit

A habit is a rule on the cast file with `when: habit`. The cast file keeps a `# more-habits` line for this insert. The first habit whose `if` holds is the one that runs. This one leaves a note. It does not run while `tend_the_yard` is ahead of it and ready.

```yaml path=cast/keeper.yaml mode=insert-before anchor=  # more-habits
  - id: light_the_lamp
    when: habit
    do:
      - note:
          id: note_lamp
          to:
            - ada
          place: yard
          text: The lamp is lit.
```

## Check, migrate, and play

The pack files changed, so `pack_rev` no longer matches. Stop `spook run` first. While it serves the pack, migrate exits 1 with `COMMIT_CONFLICT` and writes nothing.

```sh
spook check --json /tmp/mypack
spook migrate /tmp/mypack
spook check --json /tmp/mypack
```

The first check prints a JSON array and exits 1. After migrate, the check prints `[]` and exits 0.

```sh
spook run /tmp/mypack
```

```sh
spook play
```

It lists every PC and marks the ones in use. Choose Ada with the arrow keys and Enter, or type `ada` under `spook play --plain`. The first picture is the yard. This walkthrough runs the host with no GM, which is enough to try the pack locally without an API key. `travel lane` leaves for the lane and commits a round. `listen`, `wait`, `steady`, and `press` are the other player verbs.
