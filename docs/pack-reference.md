# Pack reference

Reference for people and agents writing a pack. The walkthrough is [Write your first pack](first-pack.md). What the engine promises is [Engine guarantees](engine-guarantees.md).

`spook check <pack>` is the authority for keys. An unknown key is rejected. `spook check --json <pack>` prints one array of `file`, `line`, `column`, `path`, `code`, `message`, and `hint`. The fences below are one pack that `spook check` accepts once the mesh and sprite files they name are in place. No test checks them, so whoever adds, renames or removes a key updates them by hand. A rule that names `oil`, `knife`, or `nerve` uses the item and meter files on this page.

The first key in each file is `schema`, with no version suffix.

An area, item, cast member or story may have `name`, the name a player sees. Without one, a player sees its id as written.

## Layout

| Path | What it holds |
|---|---|
| `pack.yaml` | Id, title, system, and the GM's tone. Tag `pack`. |
| `rules/verbs.yaml` | Shared verb rules. Tag `verbs`. |
| `rules/meters.yaml` | The meters every actor carries. Tag `meters`. |
| `rules/modifiers.yaml` | Optional. Modifiers that move an actor's meter for a while. Tag `modifiers`. |
| `world/areas/<id>.yaml` | One area: its description, mesh and grid, its exits, the items on its floor, the meters only it carries, and that area's rules. Tag `area`. |
| `world/items/<id>.yaml` | One item: name, equipment slot, tags, prose, and that item's rules. Tag `item`. |
| `world/meters.yaml` | Optional. The meters the world holds once. Tag `meters`. |
| `world/world.yaml` | Optional. The flags, meter bases and notes the world starts with, how its game time runs against real time, its cycles, and how high an actor climbs in one step. Tag `world`. |
| `cast/<name>.yaml` | One NPC or PC template, the meters only it carries, and its rules. Tag `cast`. |
| `story/<id>.yaml` | Rules owned by a story, and the meters only it carries. Tag `story`. |
| `assets/manifest.yaml` | The sprites a graphics client draws actors and equipment with. Tag `assets`. See [Assets](#assets). |
| `state/save.yaml` | The live world. It is the save, not a pack file. |

A rule's file is the one it lives in. The full id is `verb:<id>`, `area:<area>/<id>`, `item:<item>/<id>`, `cast:<actor>/<id>`, or `story:<story>/<id>`. `spook check --rules <pack>` prints those ids when the pack has no problems.

A verb uses the rule for it on the actor's equipment, in the order `legs`, `body`, `head`, `weapon`, `accessory`, then the target item's rule, then the target actor's, then the rule on the current area, then `rules/verbs.yaml`. A cast member's verb rule is picked by naming them while they share the actor's area, and a bare verb never reaches it. A player's `help` lists a verb only where this order reaches a rule for it and that rule's `if` holds now. When no rule matches, the verb is refused before the round with `NOT_IN_SPEC`, and the turn is not spent. A word is a verb only when some rule in the pack names it, so `use` is a verb only in a pack where some rule says `verb: use`. A habit runs only for the NPC whose cast file holds it.

`pack_rev` in the save is the hash of `pack.yaml` and the `.yaml` files in `world/`, `cast/`, `rules/` and `story/`. A mesh, an image and `assets/manifest.yaml` are no part of it, so changing one needs no migrate. After those files change, `spook migrate <pack>` stores the new hash. What migrate promises is in `docs/engine-guarantees.md`. Migrate does not fix a shape error.

## Start and shared fields

A def field is a start value or a shared value, never both. A start value is copied into the save when spawn makes the entity exist, and from then on the save owns it: a later edit to the def reaches only entities spawned after it. A shared value is read through its id each time it is needed, and the save never holds it. To change something during play, give it a start value and a component, not a shared field. Each file lists `schema` and `id` first, then its start fields, then its shared fields. `id` names the def and is neither. A `meters` list says which meters an entry carries, and each of its rows is tagged as a meter row.

| Entry | Start | Shared |
|---|---|---|
| `pack.yaml` | none | `title`, `system`, `gm_brief`, `checkpoint_every`, `commit_every` |
| An area | `items`, `flags`, `meter_bases` | `name`, `description`, `mesh`, `grid`, `entry_tile`, `exits`, `gm_notes`, `meters`, `rules` |
| An item | none | `name`, `examine_text`, `equipment_slot`, `tags`, `rules` |
| A cast member | `control_type`, `area`, `position`, `rotation`, `items`, `flags`, `meter_bases` | `name`, `examine_text`, `idle`, `meters`, `rules` |
| A story | `flags`, `meter_bases` | `name`, `meters`, `rules` |
| `world/world.yaml` | `flags`, `meter_bases`, `notes` | `time`, `cycles`, `movement` |
| A meter row | `base` | `name`, `min`, `base_cap`, `max`, `hidden` |
| A modifier row | none | `meter`, `max_stacks`, `hidden` |
| `rules/verbs.yaml` | none | every field |

`entity_ids` in the save lists every entity that exists: actors, areas and stories by id, and `world`. `spook new` writes a save with every def spawned. Opening a pack spawns nothing.

- **Before round 1**, `spook migrate` builds the starting save again from the pack. It keeps only `schema`, `world`, `seed`, `rules_rev`, `world_time`, `last_round_at` and `state_rev`, stores the new `pack_rev`, and discards any other hand edit. To change where an actor starts, change its cast file and migrate. Check refuses a def that is not in `entity_ids`, a story file included.
- **After round 1**, migrate spawns nothing. An area, story or cast member added to the pack does not exist in that save: travel does not offer it, and its rules do not fire. One removed from the pack is despawned, with every component on it. An entity that newly carries a meter gets a row at its `base`, and an action whose rule the pack dropped ends. The migrate's journal line lists every row it changed. While an actor still stands in a removed area or on a tile the area's grid no longer has, migrate refuses and writes nothing.

The start fields read the same wherever they sit, and check refuses a bad one at its file and key:

- `area` and `position`, on a cast member, are the area and the tile the actor starts on, and every cast file names both. The tile must be free to stand on, and no two cast members start on the same one. `rotation` is the way the actor faces: `n`, `ne`, `e`, `se`, `s`, `sw`, `w` or `nw`. Left out, it is `s`.
- `items`, on a cast member, is a map of item id to count, 1 or more. On an area it is a list of what lies on the floor, each with its `id`, the `tile` it lies on, and a `count` of 1 or more, which is 1 when left out.
- `flags` is a list of flag ids, each listed once, and never `busy`.
- `meter_bases` is a map of meter id to the base this entity starts at, between the meter's `min` and `base_cap`. It takes only a meter from `rules/meters.yaml` that the entity carries, so today only a cast file has one. Any other meter starts at its own row's `base`.

## Pack

`checkpoint_every` is optional. It is the number of journaled rounds and migrates between journal checkpoints. A round with a player present that changed nothing but the clock is not journaled and does not count. A migrate writes no checkpoint, so when the count comes due on one, the next checkpoint is a whole count later. The default is 100. Zero is rejected.

`commit_every` is optional. It is the number of rounds one journal line holds. The default is 1. Zero is rejected. A session also commits its line at a checkpoint and when it closes, so a crash loses at most the rounds of the line it had not committed.

`gm_brief` is optional text for the GM: the pack's tone, its narrative style, and any story goal. It is sent unchanged to every GM in its connection's login, and the AI GM puts it after its own instructions on every model call, so keep it to a few sentences (`spook check` warns past 1000 characters). Write only that, like the example below. Don't put how the GM uses its tools, the claim rules, turn handling, output format, or 'you are the GM' instructions here. Those belong to the AI GM itself. A line such as 'End the turn when every player has a verb queued' does not belong here. A pack without `gm_brief` still gets a working GM.

```yaml file=pack.yaml
schema: pack
id: reference
title: Reference
system: reference
gm_brief: >-
  A cold farmyard at dusk. Narrate in the second person, in short sentences.
```

## Areas and exits

`description` is what a viewer reads of the area. Write it as a YAML block, `description: |`, with each line indented below it.

`mesh` is required. It names a `.glb` file beside the area file, which a graphics client draws the area with. See [Assets](#assets).

A sentence everyone in the area should read belongs in the `description`. Words meant for one reader go in a `note`, and what someone has found out is a flag on them or on the world. See [Effects](#effects).

### The grid

Every area is a grid of tiles, and every actor stands on one of them. `grid.size` is `[width, height]`. A tile is `[x, y]`, counted from `[0, 0]` in the north-west corner: `x` grows east and `y` grows south. A size alone is flat, open ground, so `grid: { size: [5, 5] }` is a whole grid.

`grid.tiles` paints the tiles that differ. Each entry has a `rect`, its lowest corner and then its highest, both included, and any of these:

- `elevation` is how high the tiles are, a whole number. It is 0 when left out.
- `collision_layers` lists what they block: `movement`, `sight` and `projectiles`. A low wall may block `movement` alone, and smoke `sight` alone.
- `tags` is a list of words of your own, which the `tile_tag` condition reads. A client gets every area's tags with the grids, so keep a secret out of them.

A later entry replaces a tile an earlier one painted, with every field of it. Check refuses a rect outside the grid or with its corners swapped, and an area where every tile blocks `movement`. A grid holds at most 1,048,576 tiles.

An actor moves one tile at a time with an effect `move: { to: target }`, in any of the eight directions, and turns to face that way. One actor stands on a tile at a time. The step is refused `OUT_OF_BOUNDS` off the grid, `BLOCKED` onto a tile that blocks `movement` or diagonally between two such tiles, `NOT_ADJACENT` past the next tile, `TOO_STEEP` up more than `movement.max_climb` in `world/world.yaml`, and `OCCUPIED` onto another actor. Going down has no limit. A pack gives players the step with a verb, such as `move` in `rules/verbs.yaml` below, which a player types as `move 2,3`.

`entry_tile` is optional. It is where a teleport to the area lands when it names no `position`. Without it, the actor lands on the first open tile, by lowest `y` and then `x`.

### Exits

`exits` lists the ways out of the area, in the order a player sees them. Each has:

- `tile`, the tile an actor stands on to take it. `travel` from any other tile is refused `NOT_AT_EXIT`, and the refusal names the tile.
- `to_area` and `to_tile`, where it goes. When another actor stands on `to_tile`, the traveller lands on the nearest open tile, and of tiles as near, on the one with the lowest `y` and then `x`. Travel is refused `OCCUPIED` only when the area has no open tile.
- `to_rotation`, optional, the way the traveller faces on arrival. Left out, they keep the way they faced.
- `id`, optional. Left out, it is `<area id>.<to_area>`, such as `yard.lane`. Two exits of one area cannot share an id, so two exits to the same area need their own.
- `name`, optional, what a player reads for the exit. Left out, they read the name of the area it goes to.
- `if`, `locked_text` and `revealed_by`, all optional, below.

An exit goes one way. Write another in the other area for the way back. A traveller arrives in the round the travel ends, and an exit adds no time of its own: a rule's `cost.ticks` keeps the actor where they are until it ends.

`if` holds the same conditions as a rule's, and the exit is locked while it does not hold. It is read each time, for the actor who takes the exit, so a door opens for whoever holds the key and for no one else, and locks again when they lose it. To keep a door open for everyone, have a rule set a flag on the world or the area and read that flag. Travel through a locked exit shows `locked_text` and changes nothing. A GM reading the area or the world sees an exit whose `if` asks about the actor as locked.

`revealed_by` names a flag, and the exit is hidden until it is set: an actor sees the exit in their view and on `map`, and may travel it, once they or the world carry that flag.

A player names an exit by its id or name, or by the id or name of the area it goes to. A word that names two exits is refused `AMBIGUOUS_NAME`. A player's `map` shows each area's exits as they last saw them: at the end of each round, every actor notes the exits they can see where they stand. A hidden exit revealed while they are elsewhere shows on the map only after they go back. Where an exit goes and whether it is locked are read when `map` prints. An area no exit reaches from any PC's `area`, counting hidden and locked exits, is a warning.

### The rest of the area

`items`, `flags` and `meter_bases` are what the area starts with, as [Start and shared fields](#start-and-shared-fields) says.

`gm_notes` is optional text that only the GM reads: 2 or 3 sentences of staging for this area, such as the fiction behind an obstacle, a pacing beat, or a nudge inside the fiction for stuck players. It is not a rule, and it never changes what the engine does. A GM reads them by perceiving the area, which sends them cut at 800 characters, and the AI GM reads them there too. No view, `map` or change a player gets carries them, but anyone who can open the pack folder can read them. Keep in the `description` whatever players need to follow the story.

```yaml
name: Yard
gm_notes: >-
  Briar holds the gate because he wants a fair fight, not to stop the flour. If
  the players stall, let Nell call from the lane.
```

`meters` lists the meters only this area carries, in the shape of `rules/meters.yaml`. A rule names them, and the area's flags, with `of: area:<id>`, or `of: here` for the actor's own area. `world/areas/loft.yaml` declares `light`.

In the pack below, a wall and a ridge cross the yard, the ladder to the loft stays hidden until `found_stair` is set, and the cellar opens only to someone who holds oil.

```yaml file=world/areas/yard.yaml
schema: area
id: yard
name: Yard
mesh: yard.glb
grid:
  size: [6, 5]
  tiles:
    - rect: [[0, 2], [2, 2]]
      collision_layers: [movement, sight, projectiles]
    - rect: [[4, 1], [4, 3]]
      elevation: 1
      tags: [ridge]
entry_tile: [3, 4]
exits:
  - tile: [5, 2]
    to_area: lane
    to_tile: [0, 2]
    to_rotation: e
  - id: ladder
    name: ladder
    tile: [1, 0]
    to_area: loft
    to_tile: [1, 1]
    revealed_by: found_stair
  - tile: [0, 4]
    to_area: cellar
    to_tile: [0, 0]
    if:
      - has_item:
          subject: self
          id: oil
          count: 1
    locked_text: The cellar door is locked.
description: |
  Gravel underfoot. The yard gate stands open.
rules:
  - id: bell
    when:
      verb: bell
    cost:
      ticks: 1440
    do: []
  - id: step_through
    when:
      verb: step_through
    do:
      - move:
          to: lane
          position: [2, 2]
          rotation: e
          teleport: true
  - id: hop_back
    when:
      verb: hop_back
    do:
      - move:
          to: here
          position: [3, 4]
          teleport: true
  - id: blink
    when:
      verb: blink
      target: tile
    if:
      - within:
          tiles: 3
    do:
      - move:
          to: target
          teleport: true
```

```yaml file=world/areas/lane.yaml
schema: area
id: lane
items:
  - id: oil
    tile: [2, 2]
flags:
  - swept
name: Lane
mesh: lane.glb
grid:
  size: [5, 5]
exits:
  - tile: [0, 2]
    to_area: yard
    to_tile: [5, 2]
    to_rotation: w
description: |
  The lane runs past the yard. The lane is empty.
```

```yaml file=world/areas/loft.yaml
schema: area
id: loft
name: Loft
mesh: loft.glb
grid:
  size: [3, 3]
exits:
  - tile: [1, 1]
    to_area: yard
    to_tile: [1, 0]
description: |
  Rope, and a view of the yard. The loft smells of rope.
meters:
  - id: light
    base: 0
    min: 0
    base_cap: 6
    max: 6
    hidden: false
```

```yaml file=world/areas/cellar.yaml
schema: area
id: cellar
name: Cellar
mesh: cellar.glb
grid:
  size: [3, 3]
exits:
  - tile: [0, 0]
    to_area: yard
    to_tile: [0, 4]
description: |
  Stone, and a low door. The cellar is dark.
```

## Items

`examine_text` is prose about the item, and optional. No view shows it yet. `tags` is a list of words of your own. The file name is not the id.

Equipment is an item that names an `equipment_slot`: `legs`, `body`, `head`, `weapon` or `accessory`. The slots are the same in every pack. An actor equips an item they hold into its slot, one item to a slot, with the `equip` effect. Rules on equipment are tried in the order above, and a client draws equipment in that order too, except the `accessory`, which it never draws.

```yaml file=world/items/oil.yaml
schema: item
id: oil
name: Oil
examine_text: |
  A tin of oil.
tags: []
rules:
  - id: use
    when:
      verb: use
      target: item
    do:
      - item:
          of: self
          id: oil
          add: -1
```

```yaml file=world/items/knife.yaml
schema: item
id: knife
name: Knife
examine_text: |
  A short knife.
equipment_slot: weapon
tags: []
rules: []
```

## Cast

`control_type` is `npc` or `pc`. `examine_text` is prose about the actor, which the GM reads, and optional. A cast file does not claim a PC for a player. A player does. The file name is not the id: `cast/pc-ada.yaml` has id `ada`. What an actor has found out is a flag on that actor, and words meant for them alone are a `note`.

`area`, `position`, `rotation`, `items`, `flags` and `meter_bases` are what the actor starts with, as [Start and shared fields](#start-and-shared-fields) says. `meters` lists the meters only this actor carries, in the shape of `rules/meters.yaml`; see [Meters](#meters). `idle.eligible` says whether the idle runner may pick this NPC. `when: habit` is a habit of that NPC. Each round the runner takes the habit with the highest score among those whose `if` holds and whose `do` list expands, whether or not a player shares the area, as [Factors](#factors) says. An NPC's habits run while it has acts left: 3 in each 1440-tick window while no player is present, and 6 in each 60-tick window while one is.

To stop a rule from advancing a meter while no player is in the session, give the rule `if: players >= 1`.

```yaml file=cast/pc-ada.yaml
schema: cast
id: ada
control_type: pc
area: yard
position: [3, 3]
items:
  knife: 1
flags:
  - rested
meter_bases:
  nerve: 2
name: Ada
examine_text: |
  Ada keeps the yard.
idle:
  eligible: false
meters:
  - id: debt
    base: 0
    min: 0
    base_cap: 6
    max: 6
rules:
  - id: debt_grows
    when: habit
    if:
      - players:
          op: ">="
          value: 1
    do:
      - meter:
          of: self
          id: debt
          add: 1
```

```yaml file=cast/keeper.yaml
schema: cast
id: keeper
control_type: npc
area: lane
position: [2, 1]
rotation: w
name: Keeper
examine_text: |
  Keeper sweeps the yard.
idle:
  eligible: true
meters:
  - id: shop_day
    base: 0
    min: 0
    base_cap: 6
    max: 6
rules:
  - id: tend
    when: habit
    if:
      - all:
          - cycle:
              id: day
              from: 480
              to: 960
          - players:
              op: "=="
              value: 0
          - meter:
              of: self
              id: nerve
              op: ">="
              value: 1
      - any:
          - flag:
              of: self
              id: tended
              is: false
          - flag:
              of: ada
              id: found_stair
              is: true
      - not:
          note_exists: note_tended
      - has_item:
          subject: self
          id: oil
          count: 1
      - equipped:
          subject: self
          id: knife
      - at:
          subject: self
          area: yard
      - meter:
          of: self
          id: shop_day
          op: "<"
          value: 3
      - players:
          op: "<="
          value: 3
      - meter:
          of: ada
          id: nerve
          op: ">"
          value: "self.nerve + 1"
    do:
      - flag:
          of: self
          id: tended
          value: true
      - note:
          id: note_tended
          to:
            - ada
          area: yard
          text: The yard is swept.
```

## Story

A story file is YAML. Check refuses an empty `id` or one another story file has. Its rules take the id `story:<id>/<local>`. Verb resolution does not read them. `flags` and `meter_bases` are what the story starts with, as [Start and shared fields](#start-and-shared-fields) says. `meters` lists the meters only it carries, in the shape of `rules/meters.yaml`. A rule names them, and the story's flags, with `of: story:<id>`.

```yaml file=story/samples.yaml
schema: story
id: samples
flags:
  - untold
meters:
  - id: dread
    base: 0
    min: 0
    base_cap: 6
    max: 6
rules:
  - id: mark
    when:
      verb: mark
    do: []
  - id: spent
    when:
      change:
        meter: nerve
        crosses: "<=0"
    do:
      - flag:
          of: self
          id: spent
          value: true
      - flag:
          of: story:samples
          id: marked
          value: true
      - meter:
          of: story:samples
          id: dread
          add: 1
```

## Rules

A round starts at most 12 intents, players' first, then the GM's, then habits, and refuses each one past that `BUDGET`.

### Reading a rule line

A pack line reads as a clause. Each word keeps one part of speech and one role:

| Word | Part of speech | Role |
|---|---|---|
| `subject` | subject | the actor the verb is about: who plays the verb, or who has, is at or has equipped in a condition |
| verb | verb | the action |
| `target` | direct object | the thing the verb acts on, and nothing else |
| `of` | preposition | the entity that holds the meter, flag or item count the line names, e.g. `meter: hp, of: target` reads as "hp of the target" |
| `to` | preposition | where something ends up: a time, an area, a tile, or an indirect object |
| `from` | preposition | where something starts: a time, or the actor a distance or a line starts at |
| `at` | preposition | when or where: a time or an area |
| `via` | preposition | the way through |
| `by` | preposition | who makes a nested attempt's save and is told its outcome |

**One role per preposition.** A preposition is used only for the role it fits, and a word never changes role from one line to the next. `for` is not used, and `by` names only who makes a nested attempt. The number an attempt has to reach is `success_at`, never `target`, because `target` is only ever the thing the verb acts on. `grammar::Object` in Rust is any grammatical object a line names, including but not limited to a direct object, an indirect object or the object of a preposition.

The arrival in `tests/packs/docks/story/ending.yaml`:

```
    when:
      change:
        arrive: mill_lane
        subject: pc
    do:
      - flag:
          of: world
          id: finished
          value: true
      - show:
          to: self
          text: The cart rolls out onto the lane. That is the end.
```

reads as *when a PC (the subject) arrives at mill_lane, set the flag finished of the world to true, and show text to self.* `arrive` is the area whose arrivals the rule watches. `subject` is the actor whose arrival the rule watches; omitted, it is `any`.

The strike in `tests/packs/docks/rules/verbs.yaml`:

```
    when:
      verb: strike
      target: actor
    attempt:
      total: 1d20 + self.might
      success_at: 38
      partial_at: 32
    success:
      - meter:
          of: target
          id: hp
          add: "-(self.might / 10)"
```

reads as *the subject strikes an actor (the target): roll 1d20 plus might of self, succeed at 38, and on a success subtract might of self over 10 from hp of the target.* The subject is whoever played the verb, written `self`. `target: actor` says what the verb acts on; `of: target` says the hp belongs to it.

The take in the same file:

```
      - item:
          of: here
          id: target
          add: -1
      - item:
          of: self
          id: target
          add: 1
```

reads as *one fewer of the target item here, one more of it on self.* `id: target` names which item; `of` names whose count changes. `move: { via: target }` in the same file reads as *move the subject via the target exit*; a move may name `to` instead, the area or the tile the subject ends up on.

Mira's restock in `tests/packs/docks/cast/mira.yaml`:

```
    if:
      - cycle:
          id: day
          from: 480
          to: 960
    do:
      - item:
          of: area:docks_shop
          id: lamp_oil
          add: 4
```

reads as *while the day is from tick 480 to tick 960, add 4 lamp_oil of area:docks_shop.* A cycle window is `from` inclusive and `to` exclusive: tick 480 is inside it and tick 960 is not.

In the `shrug` rule below, `attempt: { by: target, total: 2d6 + target.nerve, success_at: 4 }` reads as *the target saves: it rolls 2d6 plus its nerve, and succeeds at 4.* Its `success` list runs when the save succeeds, and its `miss` list, the nerve loss of self and the `shrugged` flag, when it fails. `by` is the actor who makes the save; omitted, it is `self`. `self` inside it is still the rule's actor.

In the `give_oil` rule below, the nested attempt's `success_at: "self.nerve + 2"` reads as *nerve of self, plus 2*: in an [expression](#expressions) the entity comes first, then its meter.

An attempt's `total`, `success_at` and `partial_at` are each a number, and each may roll dice (`crates/engine/rules/roll.rs`):

- `total >= success_at` is a success.
- `partial_at <= total < success_at` is a partial, only when the attempt sets `partial_at`.
- Any lower total is a miss. An attempt without `partial_at` is a success or a miss.

The attempt rolls when the verb lands, after the gate admits it, its start cost is paid and its `let` has rolled: `total`, then `success_at`, then `partial_at`, each writing its own dice line. A contested defense is a `let` value that reads the target's stats, used as `success_at`, not a nested attempt (see `lunge` below). A nested attempt is a save with its own outcome: it rolls when the effects reach it, on the rule's own dice, and may have a partial band.

### Expressions

A rule number is an expression. The pack parses it once at load, and play evaluates that tree without parsing text again.

Every number in a rule line is an expression:

- an attempt's `total`, `success_at` and `partial_at`, on a rule or nested under a dash
- a meter effect's `add` and `set`, and an item effect's `add` and `max`
- a modifier effect's `add` and `ticks`
- a condition's numbers: `has_item.count`, `meter.value`, `players.value`, `within.tiles`, and `cycle.from` and `cycle.to`
- a cost's `ticks`, meter amounts and item counts
- a factor's `weight`

A rule's `let:` numbers are expressions too, and the rule's other numbers read them by id.

A number in a condition, a cost or a factor cannot roll dice. Dice there fail `spook check` on that line. A `let:` id counts as dice, because the gate reads a condition and a cost, and scoring reads a factor, before `let:` rolls, so an id read there fails the same way. An integer is still an integer.

#### Forms

| Form | Meaning |
|---|---|
| `12`, `-4` | An integer. |
| `2d6` | Roll two six-sided dice and add the faces. |
| `2d20kh1`, `2d20kl1` | Roll two twenty-sided dice and keep the higher or lower face. |
| `self.might`, `target.hp` | That actor's meter. |
| `here.light` | The actor's area's meter. |
| `world.dawn` | The world's meter, declared in `world/meters.yaml`. |
| `area:loft.light` | The named area's meter, as for `here`. |
| `story:ending.dread` | The named story's meter. |
| `mira.vigor` | That cast member's meter. |
| `attack` | The value the rule's `let:` stored under that id. |
| `high(dmg)`, `low(dmg)` | The higher or lower face of a `let:` id whose number is one dice group with no keep, such as `dmg: 2d8`. |
| `a + b`, `a - b`, `a * b`, `a / b` | Arithmetic. `/` rounds toward negative infinity. |
| `min(a, b)`, `max(a, b)` | The lower or higher value. |
| `(a + b) * c` | Parentheses. |

A bare word is a `let:` id, so it never names a meter or an entity. A `let:` number reads only the ids written above it. An id the rule's `let:` does not hold, an id a `let:` number reads at or above the line that holds it, and `high` or `low` of a number that is not one dice group with no keep fail `spook check` at the rule's line. A `let:` id that is not such a bare word, or that is an entity word or `min`, `max`, `high` or `low`, fails at its own line.

Because `/` rounds toward negative infinity, halving a loss rounds the loss up: `-(1d8 + self.might) / 2` turns 7 into −4. `-((1d8 + self.might) / 2)` turns it into −3.

`0d6`, `2d0`, more than 1000 dice in one group, a literal divisor of `0`, and a token the grammar does not accept fail `spook check` on the file and line of the expression. An unknown meter, a meter that its fixed entity (`world`, `area:<id>`, `story:<id>`, a cast id, or `self` on a cast member's own habit) does not carry, or an entity that is not `self`, `target`, `here`, `world`, `area:<id>`, `story:<id>`, or a cast id, fails the same way.

Overflow is refused when the effect is applied. That effect changes nothing. Dividing by zero at play, when the divisor is not a literal `0`, is refused the same way.

Dice derive from the world's seed and the round. A save with no `seed:` gets a fresh one the first time the world opens for play, before its first round, so two copies of a shipped pack roll differently. Writing `seed:` into `state/save.yaml` pins the dice. Each die group in one expression continues where the last one stopped. The journal line keeps a hash of the faces, and the GM reads them in its report of the round, in the form `2d6 → 4, 5 = 9 + 3`. A `let:` id that rolls writes its line with its id in front, `attack: 1d20 → 14 = 14 + 3`. Reading it writes nothing. The player does not see the faces.

### Rule fields

A rule has `id`, `when`, and `do`. It may have `if`, `factors` on a habit, `cost`, `start`, `end`, `cooldown_ticks`, `cancellable`, `let`, `attempt`, `success`, `partial`, and `miss`.

`when` is `habit`, a map with `verb` and `target`, or a map with `change`. `target` is `none`, `actor`, `area`, `exit`, `tile`, or `item`. A player types a tile as `x,y`, such as `2,3`. An omitted `target` means `none`. `say` is speech, so that id is not a rule. A built-in player command, such as `say` or `look`, cannot be a verb. Neither can `hold`, which is what the GM reads for a [hold](protocol.md) or release sent alone, and a habit cannot have that id. `when` has one of `verb` or `change`, not both.

A change rule fires when its watch becomes true. It does not fire again while the watch stays true. What the engine does with that firing is in [Engine guarantees](engine-guarantees.md). `story/samples.yaml` has a meter watch. A change rule has one watch, and check refuses a second. The other watches are:

| Watch | Fields |
|---|---|
| Arrive | `arrive` is an area id, or `here` on an area rule. `subject` is `any` (the default), `pc`, `npc`, or an actor id. |
| Leave | `leave` and `subject`, same as arrive. |
| Meter | `meter` is a meter id, on any entity that carries it. `crosses` is an operator and a number, such as `<=0`. |
| Flag | `flag` is the flag id. `becomes` is `true` or `false`. |
| Item | `item` is an item id, with `gained: true` or `lost: true`. |

A change rule has no `cost`, `start`, `end`, `cooldown_ticks`, or `cancellable`. Check rejects them. It may have `if`, `attempt`, and the outcome lists. `if` is read after the change.

Matching change rules run in scope order (shared verbs, then area, item, cast, story), then by file path, then by position in the file. They run again on the changes they just wrote, until a pass matches nothing. In one pass a rule runs at most once for each subject. The subject is the actor whose value changed. A flag or meter of the world, an area or a story has no subject, so a rule watching one runs once per change, whichever PCs are claimed, and check refuses `self`, `here`, `move`, and `attempt` in it: name the actor, or `world`. A flag counts as the world's when a rule sets it on the world, an area or a story; a flag only the save sets is not checked, and a `self` there is refused when the rule runs. A flag or meter id the world and an actor both carry fires the rule for each, and `TRIGGER_LEAK` reads it as an actor's change. Change rules run right after each action starts and right after each one ends, so a rule sees every action's change and can change the world before the next action in the round. A move to another area fires its `leave` and `arrive` watches in the round it lands, and a step inside one area fires neither. Two changes to one key inside one action count as one. They run once more at the end of the round. They run at most 4 passes each time. The next pass is recorded and does not run. Check warns when change rules set each other's watched values. A `show` or `note` on a change rule that can reach a viewer who cannot see that change is `TRIGGER_LEAK`.

`if` is a list. Each dash is one condition. `all` is and, `any` is or, and `not` negates one condition. Two conditions under one dash are rejected. A verb whose `if` does not hold is refused `INELIGIBLE`, or `MISSING_ITEM` when the condition that fails is a `has_item` at the top of the list. `subject` on `has_item`, `at`, and `equipped` is the subject of that verb: `has_item: { subject: self, id: key }` reads as *self has the key*. It is an actor: `self`, `target`, or an actor id; check refuses any other entity on that word's line. `area` on `at` is an area id. Check refuses any actor, area or story a rule or an exit names that the pack does not define. `of` on a meter, flag, or item is the entity whose value or count the line reads or changes: `self`, `target`, `here`, `world`, `area:<id>`, `story:<id>`, or an actor id. An entity `target`, in a slot or a number such as `target.hp`, is the intent's target, and check refuses it unless the rule targets an actor. On `has_item`, `equipped`, an item effect, `equip`, `unequip`, and a cost's `items`, `id: target` is the intent's target, and check refuses it unless the rule targets an item. A habit and a change rule target nothing, and an exit's `if` cannot say `target`. The habit on `cast/keeper.yaml` uses each condition. `op` is `<`, `<=`, `==`, `>=`, or `>`. `cycle` holds while the tick of the cycle `id`, world time modulo that cycle's length in `cycles`, is in `from..to`. When `from` is above `to` the window wraps past the cycle's end. `from` and `to` are ticks below the cycle's length and they differ; check compares them when they are integers, and a bound read from a meter that falls outside the cycle refuses the verb `OUT_OF_RANGE`.

Three conditions read the grid, and each one is false when the two ends are in different areas or the rule's target is neither an actor nor a tile:

- `tile_tag: { of: self, tag: ridge }` holds while the tile the actor stands on has the tag. `of` is `self`, which is also the default, or `target`, an actor's tile or the tile itself.
- `within: { from: self, to: target, tiles: 3 }` holds while the two are at most that many tiles apart. A diagonal step counts as one, and elevation does not count.
- `line_clear: { from: self, to: target, layer: sight }` holds while nothing between the two blocks `sight` or `projectiles`, whichever `layer` names. Every tile the line touches counts, but not the two ends. A tile in between also blocks when it rises above the line between their eyes, one above the tile each stands on, so a ridge hides low ground from low ground and an actor on the ridge sees over it. Actors block neither.

`from` and `to` on the last two are `self`, `target` or an actor id. Left out, `from` is `self` and `to` is `target`. The `loose` rule below reads all three.

Every verb is an action that starts and ends. `cost` is what the start costs, and it may name `ticks`, `meters`, and `items`. `cost.ticks` is how long the action takes, read for the acting actor; omitted, it ends in the round it starts. A count below 0 refuses the verb `OUT_OF_RANGE`. A cost the actor cannot pay is refused when the verb is played, and the world stays as it was. The start is checked again when the round runs it, since an earlier verb may have changed the world.

`start.counts_as_act` says whether the start uses the actor's act this round. Omitted, it is `true`. An NPC that has used its act skips its habits that round, so a drink with `counts_as_act: false` leaves the act for one. `end` may have `cost`, in `meters` and `items`, paid when the action ends, and `counts_as_act`, which is `false` when omitted. An end cost with `ticks` is rejected. Every effect lands at the end, a timed travel's arrival and a timed teleport among them. `cooldown_ticks` is the ticks the actor stays busy after the end. Omitted, it is 0. `cancellable: true` lets a player send the built-in command `cancel` while the action is under way: the action is dropped, its start cost is not refunded, and it never ends. Omitted, it is `false`, and `cancel` is refused `INELIGIBLE`. The `chant` rule below takes five ticks, then three more to recover, and may be cancelled.

`attempt` has a `total` and a `success_at`. `partial_at` is an absolute total, strictly below `success_at` when both are integers, and it needs a `partial` list. Outcome lists need an `attempt`, and a `partial` or `miss` list needs a `success` list. `do` runs on every band. `success`, `partial`, and `miss` run on that band. A yield is `do: []` with no outcome lists.

A number is an integer or an [expression](#expressions). A number in a condition, a cost or a factor cannot roll dice: check refuses it on its line.

`let` is a map of ids to numbers that the rule rolls once and reads by id. It runs first, after the gate: once the verb is admitted and its start cost is paid, each id rolls in the order written, then the attempt, then the effects. A verb that takes time rolls its `let` at its end, where its attempt rolls. A number reads an id as a bare word, `total: attack`, and a `let` number reads only the ids written above it. An id is letters, digits and `_`, not starting with a digit. It is not an entity word, such as `self` or `world`, and not `min`, `max`, `high` or `low`. Check refuses any other id at its line. An id written twice, or a second `let` in one rule, fails check at the second one's line with `'attack' is listed twice; keep one`. A roll used in more than one place goes in `let`. Dice written inline roll where they are written, so each list rolls its own inline dice, and a list that does not run rolls nothing. Each id that rolls writes one dice line with its id in front, `attack: 2d6 → 5, 2 = 7 + 1`. `high(dmg)` and `low(dmg)` read the higher and lower face of an id whose number is one dice group with no keep, such as `dmg: 2d4`. A contested defense is a `let` value that reads the target's stats, used as `success_at` and for `partial_at`, as in `lunge` below. A condition, a cost or a factor cannot read an id, since they are read before `let` rolls: check refuses the read as dice. Check also refuses, at the rule's line, an id the rule's `let` does not hold, an id a `let` number reads at or above the line that holds it, and `high` or `low` of a number that is not one dice group with no keep. A number with a comma, such as `"-max(1, high(dmg) - 1)"`, needs quotes.

#### Factors

`factors` is a list that scores a habit. Each entry has a `weight`, an integer or an expression, and may have an `if`, written as a rule's `if` is. A habit's score is the sum of the weights whose `if` holds, and 0 with no `factors`. Of the habits that can run, the one with the highest score runs. When two or more share it, the world's seed picks one, which rolls no dice. A habit whose factor cannot be read, such as a sum past the largest integer, is skipped that round. Check refuses `factors` on a rule that is not a habit.

An NPC with no habit that can run waits that round. To keep an NPC doing something, give it a habit with no `if`, such as `do: []`, and score its other habits above that one. While the GM holds an NPC, it runs no habit.

```yaml
- id: sweep_the_yard
  when: habit
  do: []
- id: greet
  when: habit
  if: [not: { note_exists: note_hello }]
  factors:
    - weight: 1
    - { weight: 2, if: { players: { op: ">=", value: 1 } } }
  do: [note: { id: note_hello, to: [ada], area: yard, text: Good day. }]
```

The flag id `busy` is rejected. An actor is busy from the start of a timed action until it ends, and then through its cooldown. A verb from a busy actor is refused `BUSY`, except `cancel`.

```yaml file=rules/verbs.yaml
schema: verbs
rules:
  - id: wait
    when:
      verb: wait
      target: none
    do: []

  - id: travel
    when:
      verb: travel
      target: exit
    do:
      - move:
          via: target

  - id: move
    when:
      verb: move
      target: tile
    do:
      - move:
          to: target

  - id: loose
    when:
      verb: loose
      target: actor
    if:
      - tile_tag:
          tag: ridge
      - within:
          tiles: 6
      - line_clear:
          layer: projectiles
    do:
      - meter:
          of: target
          id: nerve
          add: -1

  - id: greet
    when:
      verb: greet
      target: actor
    do: []

  - id: visit
    when:
      verb: visit
      target: area
    do: []

  - id: take
    when:
      verb: take
      target: item
    do:
      - item:
          of: here
          id: target
          add: -1
      - item:
          of: self
          id: target
          add: 1

  - id: press
    when:
      verb: press
    cost:
      ticks: 1
      meters:
        nerve: 1
      items:
        oil: 1
    attempt:
      total: 2d6 + self.nerve
      success_at: "6 + 2"
      partial_at: 4
    do:
      - show:
          to: ada
          text: You set your weight.
    success:
      - flag:
          of: self
          id: pressed
          value: true
    partial:
      - flag:
          of: self
          id: pressed
          value: false
    miss:
      - show:
          to: self
          text: The press slips.

  - id: meter_add
    when:
      verb: meter_add
    do:
      - meter:
          of: self
          id: nerve
          add: 1

  - id: meter_set
    when:
      verb: meter_set
      target: actor
    do:
      - meter:
          of: target
          id: nerve
          set: 3

  - id: chant
    when:
      verb: chant
    cost:
      ticks: 5
    start:
      counts_as_act: true
    end:
      cost:
        meters:
          nerve: 1
      counts_as_act: false
    cooldown_ticks: 3
    cancellable: true
    do: []

  - id: shrug
    when:
      verb: shrug
      target: actor
    do:
      - attempt:
          by: target
          total: 2d6 + target.nerve
          success_at: 4
          success:
            - show:
                to: self
                text: They hold their nerve.
          miss:
            - meter:
                of: self
                id: nerve
                add: -1
            - flag:
                of: self
                id: shrugged
                value: true

  - id: lunge
    when:
      verb: lunge
      target: actor
    let:
      attack: 2d6 + self.nerve
      dodge: 2d6 + target.nerve
      dmg: 2d4
    attempt:
      total: attack
      success_at: dodge
      partial_at: dodge - 2
    success:
      - meter:
          of: target
          id: nerve
          add: "-max(1, high(dmg) - 1)"
    partial:
      - meter:
          of: target
          id: nerve
          add: -low(dmg)

  - id: leave_note
    when:
      verb: leave_note
    do:
      - note:
          id: note_lane
          to:
            - ada
          area: yard
          text: A chalk mark points down the lane.

  - id: ring_bell
    when:
      verb: ring_bell
    do:
      - show:
          to: here
          text: A bell rings once.

  - id: advance_day
    when:
      verb: advance_day
    do:
      - meter:
          of: keeper
          id: shop_day
          add: 1

  - id: dawn_nears
    when:
      verb: dawn_nears
    do:
      - meter:
          of: world
          id: dawn
          add: -1

  - id: remember
    when:
      verb: remember
    do:
      - memory:
          to: self
          text: The gate was open at dawn.

  - id: give_oil
    when:
      verb: give_oil
    do:
      - attempt:
          total: 2d6 + self.nerve
          success_at: "self.nerve + 2"
          miss:
            - item:
                of: here
                id: oil
                add: 1
                max: 4

  - id: show_stair
    when:
      verb: show_stair
    do:
      - flag:
          of: self
          id: found_stair
          value: true

  - id: scorch
    when:
      verb: scorch
      target: actor
    do:
      - modifier:
          to: target
          id: burn
          add: -2
          ticks: 10

  - id: arm
    when:
      verb: arm
    do:
      - equip:
          subject: self
          id: knife

  - id: disarm
    when:
      verb: disarm
    do:
      - unequip:
          subject: keeper
          id: knife
```

`travel` follows an exit of the current area, and `via: target` is the exit the player named. `move` takes one step, and `to: target` is the tile they named.

## Assets

Assets are the files a graphics client draws a pack with. Every area needs a mesh and every actor a sprite sheet, so `assets/manifest.yaml` is required. Equipment sprite sheets and portraits are optional. The engine reads none of them while it plays. The host sends them to each client as one [asset bundle](protocol.md#assets).

- An area names its mesh with `mesh: yard.glb`, a binary glTF 2.0 file beside the area file. Areas may share one.
- `assets/manifest.yaml` lists the sprites, each a path from `assets/` with `/` and no `..`.
- The meshes and sprites hold at most 255 MiB together.

`actors` holds a `sprite_sheet` for each actor by id, and an optional `portrait`, a PNG of any size. `equipment` may hold a sprite sheet for an item whose `equipment_slot` is `legs`, `body`, `head` or `weapon`, by item id. A client draws it over the sprite sheet of the actor who has it equipped, in slot order, so draw both with the same frames. Equipment with no sprite sheet is not drawn on the actor, and a client shows its own default icon for it.

A sprite sheet is a PNG `file` cut into frames of one size with no padding. It has one row for each of its `directions`, and each row holds the frames of `idle`, `walk`, `attack`, `hit` and `ko`, in that order. Each of those five has its `frame_count` and its `fps`, the frames shown in a second. `directions: 5` draws S, SE, E, NE and N, top to bottom, and a client mirrors them for SW, W and NW. `directions: 8` draws S, SE, E, NE, N, NW, W and SW.

```yaml file=assets/manifest.yaml
schema: assets
actors:
  ada:
    portrait: actors/ada_portrait.png
    sprite_sheet:
      file: actors/ada.png
      directions: 5
      animations:
        idle: { frame_count: 2, fps: 2 }
        walk: { frame_count: 4, fps: 8 }
        attack: { frame_count: 3, fps: 10 }
        hit: { frame_count: 1, fps: 1 }
        ko: { frame_count: 1, fps: 1 }
  keeper:
    sprite_sheet:
      file: actors/keeper.png
      directions: 5
      animations:
        idle: { frame_count: 2, fps: 2 }
        walk: { frame_count: 4, fps: 8 }
        attack: { frame_count: 3, fps: 10 }
        hit: { frame_count: 1, fps: 1 }
        ko: { frame_count: 1, fps: 1 }
equipment:
  knife:
    file: equipment/knife.png
    directions: 5
    animations:
      idle: { frame_count: 2, fps: 2 }
      walk: { frame_count: 4, fps: 8 }
      attack: { frame_count: 3, fps: 10 }
      hit: { frame_count: 1, fps: 1 }
      ko: { frame_count: 1, fps: 1 }
```

`spook check` refuses a missing manifest, an area with no mesh and an actor with no sprite sheet. It reads each file's header and refuses a missing file, one outside the pack, a mesh that is not a whole binary glTF 2.0 file, a sprite sheet whose size does not fit its frames and directions, and one for an item with no slot that is drawn. `spook run` refuses to start on the same problems. An asset may change under a campaign without a migrate, and the host sends the new files the next time it starts. `packs/demo-d20` has a placeholder for everything, and `spook new` writes one for each area and actor. Copy those until you have art. This repository stores the `.png` and `.glb` files in its packs with [Git LFS](https://git-lfs.com), and a pack in a repository of its own can do the same.

## Meters

`min` is the floor, `base_cap` is the trained cap, and `max` is as high as current can go. Current is base plus offset, and it is not stored. An optional `name` is what a player reads for the meter in a view and a change sentence. Without it, `spook play` shows the id with spaces for underscores and a capital first letter, so `assassination_debt` reads `Assassination debt`. A meter's entity is the one whose file declares it:

- `rules/meters.yaml` gives the meter to every actor.
- `meters:` in `cast/<name>.yaml` gives it to that one actor. The id is refused when `rules/meters.yaml` or another cast file has it too. `cast/keeper.yaml` declares `shop_day`.
- `meters:` in `world/areas/<id>.yaml` gives it to that one area, and `meters:` in `story/<id>.yaml` to that one story. The id is refused when `rules/meters.yaml`, a cast, area or other story file has it too, and a story's also when `world/meters.yaml` has it. `world/areas/loft.yaml` declares `light`, and `story/samples.yaml` declares `dread`.
- `world/meters.yaml` gives it to the world, saved once under `meters.world` and shared by every rule that names `of: world`. The world and an actor or area may each declare a meter with the same id, and `of` picks which one.

`base` is the base a spawned entity's row starts at, with an offset of 0, unless the entity's `meter_bases` names another. The save has a row for every meter a spawned entity carries, and a write that brings a meter back to its base keeps the row. A changed `base` reaches only entities spawned after it. After round 1, migrate gives each entity a row at `base` for a meter the pack newly gives it, and drops a meter the pack no longer gives it. A save with a missing row, or with a row the pack does not give, is refused until migrate fixes it.

A meter effect, condition or read whose `of` is fixed by the pack names one entity: `world`, `area:<id>`, `story:<id>`, an actor id, or `self` on a cast member's own habit. Check refuses one that names a meter that entity does not carry. `target` and other entities known only at play time are not guessed.

Visibility: the GM sees every meter change. An actor's meter change is shown to that actor only, not to others in the same area. A world meter is hidden from players unless its row says `hidden: false`; then every player sees its changes and its current value in their view. A story or area meter is hidden the same way; with `hidden: false` every player sees a story meter's changes, and the players standing in an area see that area's, but neither is listed in a view. `hidden: true` keeps an actor's meter off that actor's own view. A flag change, on an actor, an area, a story or the world, is never shown to a player: use a meter with `hidden: false`, the area's prose or a note for state players should see.

```yaml file=rules/meters.yaml
schema: meters
meters:
  - id: nerve
    base: 1
    name: Nerve
    min: 0
    base_cap: 100
    max: 110
```

```yaml file=world/meters.yaml
schema: meters
meters:
  - id: dawn
    base: 6
    min: 0
    base_cap: 6
    max: 6
    hidden: false
```

`world/world.yaml` holds what the world itself starts with, how its game time runs against real time, its cycles, and how actors move. `flags`, `meter_bases` and `notes` are start fields, and `time`, `cycles` and `movement` are shared, as [Start and shared fields](#start-and-shared-fields) says. Each note has `id`, `to`, an optional `area` and `text`, like the `note` [effect](#effects). Check refuses two notes with one id, a `to` that is not a cast id and an `area` that is not an area.

Game time is counted in ticks, and players and the GM see plain ticks. `time` may be left out, and so may each of its keys, which then keeps the default the file below shows. `idle` is `on` or `off`, and says whether rounds play while no player is present. `heartbeat_ms` is the real milliseconds between rounds while a player is present, and `round_every_real_seconds` is the real seconds between them while none is. `live_ticks_per_round` and `idle_ticks_per_round` are the ticks one round takes, with and without a player present. So by default a verb that costs 10 ticks takes 6 real seconds. `idle_catchup_max_rounds` is the most rounds one catch-up runs, and `idle_max_ticks_per_real_hour` is the ticks one real hour of absence may write. `cycles` names each cycle a `cycle` condition reads, with its length in ticks; it may be left out. Check refuses an `idle` that is not `on` or `off`, a negative number, a `heartbeat_ms`, `round_every_real_seconds` or `idle_ticks_per_round` of 0, and a cycle of 0 ticks.

`movement.max_climb` is how much higher than their own tile an actor may step, a whole number of 0 or more. It is 1 when left out.

```yaml file=world/world.yaml
schema: world
flags:
  - snowed_in
notes:
  - id: note_oil_low
    to:
      - ada
    area: yard
    text: The oil is low.
time:
  idle: on
  round_every_real_seconds: 300
  idle_ticks_per_round: 60
  live_ticks_per_round: 1
  heartbeat_ms: 600
  idle_catchup_max_rounds: 12
  idle_max_ticks_per_real_hour: 480
cycles:
  day: 1440
movement:
  max_climb: 1
```

## Modifiers

A modifier changes one actor meter for a while, then expires. Each row has `id` and `meter`, and may have `max_stacks` and `hidden`. `meter` is a meter in `rules/meters.yaml` or a cast file, and check refuses any other.

A `modifier` effect names `to`, `id`, `add`, and `ticks`, such as `scorch` in `rules/verbs.yaml`. `ticks` is how long this application lasts, 1 or more, and check refuses an effect without it. `add` and `ticks` are integers or expressions, as on a meter; a `ticks` below 1 at play refuses the effect `OUT_OF_RANGE`. Any rule may apply any modifier, and each application keeps its own `add` as one stack. The meter's current value adds every stack of every modifier on it, so two modifiers on one meter both count. Nothing is written to the meter's offset.

`max_stacks` is optional. It is the most stacks one actor can hold of that modifier, from any source. The default is 1, so a modifier left without it does not stack. At `max_stacks`, an application stronger than the weakest stack, by absolute value, replaces it. A weaker or equal one changes no stack. Strength ignores sign, so use two modifiers for a buff and a debuff.

Below `max_stacks`, an application adds a stack. The modifier has one clock for all its stacks. It keeps the tick it expires at and `max_ticks`, the longest `ticks` applied so far. Every application, stronger, weaker or equal, adds its `ticks` to the ticks left, up to the longest burn so far, this one included. So the end becomes now plus the smaller of ticks left plus `ticks` and the larger of `max_ticks` and `ticks`, and `max_ticks` becomes that larger one. A 3 tick burn with 2 ticks left, hit by a 2 tick burn, has 3 ticks left. Hit by a 4 tick burn instead, it has 4. When the world reaches the end, the modifier expires and all its stacks go in that round. A modifier that should come from an area, such as fog, is applied to the actor by a change rule on that area.

The save keeps each actor's modifiers under `modifiers`, with the meter, the tick it ends at as `until`, `max_ticks`, and the list of stacks. `spook migrate` drops a modifier the pack no longer defines, or one whose row now names another meter. When a row lowers `max_stacks`, an actor holding more keeps them until the next application, which drops the weakest extras first. The GM sees each change as `modifier <actor> <id>`, and the meter's own change with it. A player sees that key for their own actor only, and not when the row says `hidden: true`.

```yaml file=rules/modifiers.yaml
schema: modifiers
modifiers:
  - id: burn
    meter: nerve
    max_stacks: 3
  - id: fog
    meter: nerve
    hidden: true
```

## Effects

One effect under each dash. The rules in `rules/verbs.yaml` are the examples. `step_through`, `hop_back` and `blink` on the yard are the teleports.

`attempt` under a dash is a nested attempt: a save with its own outcome. It has `total`, `success_at`, an optional `partial_at`, and `success`, `partial` and `miss` lists, any of which may be left out. Its outcome runs one list, which may hold further nested attempts. `by` is the actor who makes the save and is told its outcome; omitted, it is `self`, and check refuses `by: target` unless the rule targets an actor. `self` inside it is still the rule's actor, and its dice are the rule's own, taken in order. `partial_at` and a `partial` list need each other, and a constant `partial_at` is below a constant `success_at`, as on a rule's attempt. A contested defense is not a nested attempt: it is a `let` value that reads the target's stats, used as `success_at`.

`move` puts the actor on a tile. It has four shapes, and check refuses any other mix of keys:

- `move: { via: target }` takes the exit the player named, on a rule with `target: exit`.
- `move: { to: target }` is one step onto the tile the player named, on a rule with `target: tile`. [The grid](#the-grid) says when it is refused.
- `move: { to: <area id>, teleport: true }` lands in that area, on `position` when it names one, or else on the area's `entry_tile` or first open tile.
- `move: { to: here, position: [x, y], teleport: true }` lands on a tile of the actor's own area, and `move: { to: target, teleport: true }` on the tile the player named.

A teleport may set `rotation`. Without it, the actor keeps the way they faced. A teleport onto a tile where another actor stands lands on the nearest open one. A teleport with `to: here` or `to: target` is refused `OUT_OF_BOUNDS` or `BLOCKED` for a tile no actor can stand on. `teleport: true` in `rules/verbs.yaml` is a warning.

`item` moves a count of an item. `of: here` is the floor of the tile the actor stands on, so `take` reaches only that tile and `drop` adds to what lies there. `of: area:<id>` needs a `tile: [x, y]`, the tile of that area it lies on. An item may lie on a tile that blocks `movement`, such as a table.

`note` names its readers as `to` and its area as `area`. It is stored on the save under `notes.world`, keyed by the note's `id`, with its `to` in order and listed once. A note is shown to everyone named in `to`, wherever they are, and to anyone standing in `area`. Area descriptions and note text are shown as written to everyone who reads them. `show` is one-off text for the people its `to` names, written on the round and left out of the save. `to` is `self`, `here`, or an actor id. A world change rule may leave it out, and then it is every player present; check refuses a missing `to` anywhere else. A rule that should not show its text to everyone it names gets an `if`. `memory` writes a memory line to the actor `to` names. The save has one key for each component, such as `meters`, `flags`, `items` and `modifiers`, and under it one row for each entity that holds the component. A row's key is the entity as a rule's `of` names it: an actor id, `area:<id>`, `story:<id>` or `world`. An actor is also listed under `control_types`, `actor_areas` and `transforms`, which holds the `position` and `rotation` in that area. `floor_items` lists what lies in each area, by tile. `entity_ids` lists every entity that exists, and each one has a row for every meter it carries, as [Start and shared fields](#start-and-shared-fields) and [Meters](#meters) say. The save lists an actor's action state under `acts` only while it differs from that of an actor who has not acted.

`flag` sets a flag on its `of` or takes it off. Any actor, area, story or the world may carry any flag but `busy`, and a `flags` list starts an entity with some. A flag that is not set reads false. Check warns about a flag a condition or an exit's `revealed_by` names that no rule or flags list sets and no save holds, which is most often a misspelt id.

`equip` puts an item the actor holds into its slot, in place of what was there. `unequip` empties the slot that item is in. An item the actor stops holding leaves its slot by itself. `equip` and `unequip` are refused `NOT_EQUIPMENT` for an item with no `equipment_slot`, and `equip` is refused `MISSING_ITEM` for an item the actor does not hold. `subject` on those effects, and on `has_item`, `at`, and `equipped`, is the subject of that verb. `to` on `modifier` and `memory` is who the modifier or the memory line lands on: an actor, as `subject` is. `of` on a meter, flag, or item is the entity whose value or count the line reads or changes.

## Check codes

`spook check` prints one line per problem: `file:line: message (CODE)` when it has a line, or `file: path: message (CODE)` when the location is a key path. A clean pack prints `no problems` and exits 0. `WARNING` is printed and does not by itself fail the command. Any other code exits 1. `--json` prints the same records as one array, and `hint` is the fix when the message doesn't already say it.

The message and the hint can change. The code stays.

| Code | Fix hint |
|---|---|
| `SCHEMA` | The diagnostic's `message`, and its `hint` when it has one. A bad shape, an unknown key, or an unknown id. |
| `NOT_IN_SPEC` | `add <file>` when a file the loader requires is missing. |
| `PACK_REV_MISMATCH` | `run spook migrate to bring the save to the pack files` |
| `RULES_REV_MISMATCH` | `start a fresh save` |
| `HAND_EDIT` | `run spook migrate to keep the edit, or restore the file` |
| `TRIGGER_LEAK` | `address that output to self, or to here when the area can see the change` |
| `WARNING` | An unreachable area: `add an exit to it in an area a PC can reach`. `teleport: true` in `rules/verbs.yaml`: `teleport belongs on an author rule, not in verbs.yaml`. A trigger cycle: `stop one rule in the cycle from setting the next watched value`. |
