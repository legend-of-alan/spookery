Feature: spook check explains a broken pack

  Scenario Outline: A copy of the docks pack passes in either output form
    Given a docks session
    When the operator runs <command>
    Then the command exits 0
    And stdout says "<stdout>"
    And stderr is empty
    And the pack bytes are unchanged

    Examples:
      | command            | stdout      |
      | spook check        | no problems |
      | spook check --json | []          |

  Scenario Outline: A broken copy names the error
    Given a docks session
    When the copy is broken by "<breakage>"
    And the operator runs spook check
    Then the command exits 1
    And the report names "<file>"
    And the report names "<code>"
    And the report names "<phrase>"
    And the report has a location for "<file>"
    And stdout is empty
    And the pack bytes are unchanged

    Examples:
      | breakage                                 | file                        | code              | phrase                                                                                                                         |
      | missing when                             | rules/verbs.yaml            | SCHEMA            | missing field 'when'                                                                                                           |
      | unknown field                            | rules/verbs.yaml            | SCHEMA            | unknown field                                                                                                                  |
      | duplicate verb                           | rules/verbs.yaml            | SCHEMA            | listed twice                                                                                                                   |
      | unknown format tag                       | rules/verbs.yaml            | SCHEMA            | does not use                                                                                                                   |
      | missing meters                           | rules/meters.yaml           | NOT_IN_SPEC       | missing                                                                                                                        |
      | zero commit_every                        | pack.yaml                   | SCHEMA            | commit_every is 0                                                                                                              |
      | zero checkpoint_every                    | pack.yaml                   | SCHEMA            | checkpoint_every is 0                                                                                                          |
      | gm_notes in pack.yaml                    | pack.yaml                   | SCHEMA            | unknown field 'gm_notes'                                                                                                       |
      | meter min above base_cap                 | rules/meters.yaml           | SCHEMA            | min above base_cap                                                                                                             |
      | meter base_cap above max                 | rules/meters.yaml           | SCHEMA            | base_cap above max                                                                                                             |
      | meter base outside its range             | rules/meters.yaml           | SCHEMA            | base outside min and base_cap                                                                                                  |
      | unknown meter key                        | rules/meters.yaml           | SCHEMA            | meters.yaml:4: unknown field 'kind'                                                                                            |
      | pack_rev mismatch                        | state/save.yaml             | PACK_REV_MISMATCH | pack_rev                                                                                                                       |
      | a control type with two keys             | state/save.yaml             | SCHEMA            | two keys where one belongs                                                                                                     |
      | an empty tags key                        | world/items/latch.yaml      | SCHEMA            | or write [] for none                                                                                                           |
      | an empty modifiers key                   | state/save.yaml             | SCHEMA            | or write {} for none                                                                                                           |
      | exit to an unknown area                  | world/areas/docks_shop.yaml | SCHEMA            | exit 'docks_shop.nowhere' names 'nowhere', which is not an area                                                                |
      | a leftover map                           | world/map.yaml              | SCHEMA            | exits are in the area files, so nothing reads this file                                                                        |
      | a target alias                           | rules/verbs.yaml            | SCHEMA            | not a target kind                                                                                                              |
      | a verb named look                        | rules/verbs.yaml            | SCHEMA            | 'look' is a built-in command                                                                                                   |
      | a verb named say                         | rules/verbs.yaml            | SCHEMA            | 'say' is a built-in command                                                                                                    |
      | a rule with id say                       | rules/verbs.yaml            | SCHEMA            | a rule id is empty or is say                                                                                                   |
      | flags under idle                         | cast/pc-rowan.yaml          | SCHEMA            | unknown field                                                                                                                  |
      | a cast role named kind                   | cast/pc-rowan.yaml          | SCHEMA            | unknown field 'kind'                                                                                                           |
      | idle maybe                               | world/world.yaml            | SCHEMA            | not on or off                                                                                                                  |
      | empty idle                               | world/world.yaml            | SCHEMA            | world.yaml:3: this YAML could not be read                                                                                      |
      | zero round interval                      | world/world.yaml            | SCHEMA            | round_every_real_seconds                                                                                                       |
      | zero heartbeat                           | world/world.yaml            | SCHEMA            | heartbeat_ms                                                                                                                   |
      | zero idle ticks                          | world/world.yaml            | SCHEMA            | idle_ticks_per_round                                                                                                           |
      | a zero-tick cycle                        | world/world.yaml            | SCHEMA            | cycle day is 0                                                                                                                 |
      | a cycle past its length                  | cast/mira.yaml              | SCHEMA            | cycle bound is not below cycle day                                                                                             |
      | an unknown cycle                         | cast/mira.yaml              | SCHEMA            | no cycle tide                                                                                                                  |
      | world as an actor                        | world/areas/gate_yard.yaml  | SCHEMA            | 'world' is not an actor                                                                                                        |
      | target on a verb with none               | rules/verbs.yaml            | SCHEMA            | in of:, but its target is none                                                                                                 |
      | a meter on an item verb's target         | rules/verbs.yaml            | SCHEMA            | in of:, but its target is item                                                                                                 |
      | a meter on a travel verb's target        | rules/verbs.yaml            | SCHEMA            | in of:, but its target is exit                                                                                                 |
      | id: target with no target                | rules/verbs.yaml            | SCHEMA            | in id:, but its target is none                                                                                                 |
      | a save by target with none               | rules/verbs.yaml            | SCHEMA            | in by:, but its target is none                                                                                                 |
      | target on an exit                        | world/areas/gate_yard.yaml  | SCHEMA            | but an exit has no target                                                                                                      |
      | an unknown area in an exit's if          | world/areas/docks_shop.yaml | SCHEMA            | exit 'docks_shop.docks_street' names 'area:ghost', which is not an entity                                                      |
      | a meter on the wrong actor               | cast/bram.yaml              | SCHEMA            | only mira carries meter 'shop_day'                                                                                             |
      | a cast meter that is global              | cast/mira.yaml              | SCHEMA            | meter 'vigor' is already in rules/meters.yaml                                                                                  |
      | a meter its actor lacks                  | cast/mira.yaml              | SCHEMA            | mira carries no meter 'dawn'                                                                                                   |
      | self in a world change rule              | story/tide.yaml             | SCHEMA            | rule 'mark' watches a world change, which has no self                                                                          |
      | self in a world change rule's number     | story/tide.yaml             | SCHEMA            | rule 'mark' watches a world change, which has no self                                                                          |
      | an attempt in a world change rule        | story/tide.yaml             | SCHEMA            | rule 'mark' watches a world change, which has no self                                                                          |
      | a show with no to                        | rules/verbs.yaml            | SCHEMA            | rule 'ring' has a show with no to                                                                                              |
      | a show to a named actor on an arrival    | story/greet.yaml            | TRIGGER_LEAK      | leak                                                                                                                           |
      | max_stacks 0                             | rules/modifiers.yaml        | SCHEMA            | max_stacks below 1                                                                                                             |
      | a modifier of no meter                   | rules/modifiers.yaml        | SCHEMA            | meter 'warmth'                                                                                                                 |
      | a modifier for 0 ticks                   | rules/verbs.yaml            | SCHEMA            | a modifier effect has ticks below 1                                                                                            |
      | a modifier listed twice                  | rules/modifiers.yaml        | SCHEMA            | modifiers.yaml:6: modifier 'fatigue' is listed twice                                                                           |
      | an undefined modifier                    | rules/verbs.yaml            | SCHEMA            | modifier 'scorch', which is not in rules/modifiers.yaml                                                                        |
      | a story meter the world declares         | story/ending.yaml           | SCHEMA            | meter 'dawn' is already in world/meters.yaml                                                                                   |
      | a story meter a cast declares            | story/ending.yaml           | SCHEMA            | already declared in another cast, area or story file                                                                           |
      | a story meter on the wrong story         | story/prologue.yaml         | SCHEMA            | but only story:ending carries meter 'dread'                                                                                    |
      | an undeclared area meter                 | rules/verbs.yaml            | SCHEMA            | area:docks_street carries no meter 'light'                                                                                     |
      | a repeated story id                      | story/later.yaml            | SCHEMA            | story 'ending' is already defined                                                                                              |
      | an empty story id                        | story/ending.yaml           | SCHEMA            | id is empty                                                                                                                    |
      | a verb named cancel                      | rules/verbs.yaml            | SCHEMA            | 'cancel' is a built-in command                                                                                                 |
      | a verb named hold                        | rules/verbs.yaml            | SCHEMA            | verb 'hold' is the GM's hold                                                                                                   |
      | a habit named hold                       | cast/mira.yaml              | SCHEMA            | habit 'hold' is the GM's hold                                                                                                  |
      | a saved item with no definition          | state/save.yaml             | SCHEMA            | unknown item 'ghost'                                                                                                           |
      | an unknown rule item                     | rules/verbs.yaml            | SCHEMA            | rules[9]: unknown item 'ghost'                                                                                                 |
      | an item effect on a story                | rules/verbs.yaml            | SCHEMA            | item 'tonic', but story:ending cannot carry items                                                                              |
      | partial_at without partial               | rules/verbs.yaml            | SCHEMA            | without a partial                                                                                                              |
      | partial without partial_at               | rules/verbs.yaml            | SCHEMA            | without partial_at                                                                                                             |
      | partial_at above success_at              | rules/verbs.yaml            | SCHEMA            | at or above success_at                                                                                                         |
      | partial without an attempt               | rules/verbs.yaml            | SCHEMA            | verbs.yaml:97: rule 'press' lists an outcome without                                                                           |
      | a miss without success                   | rules/verbs.yaml            | SCHEMA            | verbs.yaml:97: rule 'press' has an attempt without                                                                             |
      | a change rule with a cooldown            | story/ending.yaml           | SCHEMA            | ending.yaml:4: rule 'lane_clear' has a cost, start                                                                             |
      | a nested partial_at without partial      | rules/verbs.yaml            | SCHEMA            | rule 'press' sets partial_at without a partial list                                                                            |
      | a cast id world                          | cast/world.yaml             | SCHEMA            | id world names another kind of entity                                                                                          |
      | a cast id area:x                         | cast/x.yaml                 | SCHEMA            | id area:x names another kind of entity                                                                                         |
      | a cast id bob:                           | cast/bob.yaml               | SCHEMA            | id bob: contains ':', which                                                                                                    |
      | a saved actor world                      | state/save.yaml             | SCHEMA            | the world cannot have control_types                                                                                            |
      | a saved actor x:                         | state/save.yaml             | SCHEMA            | 'x:' is not an entity id                                                                                                       |
      | a save with no entity_ids                | state/save.yaml             | SCHEMA            | entity_ids does not list world                                                                                                 |
      | entity_ids without world                 | state/save.yaml             | SCHEMA            | entity_ids does not list world                                                                                                 |
      | a spawned area the pack lacks            | state/save.yaml             | SCHEMA            | area:cellar is in entity_ids, but the pack does not define it                                                                  |
      | a story file added before round 1        | state/save.yaml             | SCHEMA            | story:later is not in entity_ids                                                                                               |
      | a spawned actor with no area             | state/save.yaml             | SCHEMA            | actor 'rowan' has no area                                                                                                      |
      | a spawned actor with no control type     | state/save.yaml             | SCHEMA            | actor 'rowan' has no control type                                                                                              |
      | equipment in an unknown slot             | world/items/latch.yaml      | SCHEMA            | unknown 'belt'; use one of legs, body, head, weapon, accessory                                                                 |
      | a missing sprite sheet file              | assets/manifest.yaml        | SCHEMA            | actors.rowan.sprite_sheet: assets/actors/rowan.png is missing                                                                  |
      | a save with equipment in another slot    | state/save.yaml             | SCHEMA            | actor 'rowan' has 'latch' in slot 'body', which is not its slot                                                                |
      | a missing portrait                       | assets/manifest.yaml        | SCHEMA            | actors.rowan.portrait: assets/actors/rowan_portrait.png is missing                                                             |
      | a missing asset manifest                 | assets/manifest.yaml        | NOT_IN_SPEC       | assets/manifest.yaml is missing; add assets/manifest.yaml                                                                      |
      | an area with no mesh                     | world/areas/loft.yaml       | SCHEMA            | missing field 'mesh'; add 'mesh'                                                                                               |
      | an actor with no sprite sheet            | assets/manifest.yaml        | SCHEMA            | actors.wren: actor 'wren' has no sprite sheet; add the actor and its sprite sheet                                              |
      | assets too large together                | assets/manifest.yaml        | SCHEMA            | bytes together, over 267386880; make the files smaller, or name fewer                                                          |
      | a mesh that is no glTF                   | world/areas/docks_shop.yaml | SCHEMA            | docks_shop.glb is not a whole binary glTF 2.0 file                                                                             |
      | a missing mesh file                      | world/areas/docks_shop.yaml | SCHEMA            | mesh: world/areas/docks_shop.glb is missing                                                                                    |
      | a sprite sheet path outside the pack     | assets/manifest.yaml        | SCHEMA            | the path 'assets/../../rowan.png' leaves the pack                                                                              |
      | a mesh path outside the pack             | world/areas/docks_shop.yaml | SCHEMA            | the path 'world/areas/../../../shop.glb' leaves the pack                                                                       |
      | a mesh in glTF 1.0                       | world/areas/docks_shop.yaml | SCHEMA            | docks_shop.glb is not a whole binary glTF 2.0 file                                                                             |
      | a mesh cut short                         | world/areas/docks_shop.yaml | SCHEMA            | docks_shop.glb is not a whole binary glTF 2.0 file                                                                             |
      | a sprite sheet that is no PNG            | assets/manifest.yaml        | SCHEMA            | equipment.latch: assets/equipment/latch.png is not a PNG                                                                       |
      | a sprite sheet too narrow for its frames | assets/manifest.yaml        | SCHEMA            | rowan.png is 5x5, which does not hold 6 frames across and 5 directions down                                                    |
      | a sprite sheet with too few rows         | assets/manifest.yaml        | SCHEMA            | rowan.png is 5x5, which does not hold 5 frames across and 8 directions down                                                    |
      | a missing animation                      | assets/manifest.yaml        | SCHEMA            | the animations are [attack, hit, idle, walk]                                                                                   |
      | an animation of its own                  | assets/manifest.yaml        | SCHEMA            | the animations are [attack, dance, hit, idle, ko, walk]                                                                        |
      | an animation with no frames              | assets/manifest.yaml        | SCHEMA            | an animation has 0 frames or 0 fps                                                                                             |
      | a sprite sheet with 4 directions         | assets/manifest.yaml        | SCHEMA            | directions is 4; write 5 or 8                                                                                                  |
      | a sprite sheet for a slotless item       | assets/manifest.yaml        | SCHEMA            | equipment.tonic: item 'tonic' has no equipment_slot that is drawn                                                              |
      | a sprite sheet for an accessory          | assets/manifest.yaml        | SCHEMA            | equipment.latch: item 'latch' has no equipment_slot that is drawn                                                              |
      | a sprite sheet for an unknown item       | assets/manifest.yaml        | SCHEMA            | unknown item 'ghost'                                                                                                           |
      | a sprite sheet for an unknown actor      | assets/manifest.yaml        | SCHEMA            | unknown actor 'ghost'                                                                                                          |
      | an unknown start item                    | cast/pc-rowan.yaml          | SCHEMA            | items.ghost: unknown item 'ghost'                                                                                              |
      | an items list on a story                 | story/ending.yaml           | SCHEMA            | unknown field 'items'                                                                                                          |
      | an items list on the world               | world/world.yaml            | SCHEMA            | unknown field 'items'                                                                                                          |
      | a cast area that is no area              | cast/pc-rowan.yaml          | SCHEMA            | area: area names 'nowhere', which is not an area                                                                               |
      | a note area that is no area              | world/world.yaml            | SCHEMA            | notes[1].area: area names 'nowhere', which is not an area                                                                      |
      | a cast file with no area                 | cast/pc-rowan.yaml          | SCHEMA            | missing field 'area'                                                                                                           |
      | a start flag busy                        | world/world.yaml            | SCHEMA            | flags[0]: flag id busy is not a flag                                                                                           |
      | a start flag listed twice                | world/areas/loft.yaml       | SCHEMA            | flags[1]: flag 'dusty' is listed twice                                                                                         |
      | a start base of an unknown meter         | cast/pc-rowan.yaml          | SCHEMA            | meter_bases.ghost: meter_bases names 'ghost', but rowan carries no such meter from rules/meters.yaml                           |
      | a start base of the actor's own meter    | cast/pc-rowan.yaml          | SCHEMA            | meter_bases.assassination_debt: meter_bases names 'assassination_debt', but rowan carries no such meter from rules/meters.yaml |
      | a start base of an area's own meter      | world/areas/docks_shop.yaml | SCHEMA            | meter_bases.comfort: meter_bases names 'comfort', but area:docks_shop carries no such meter from rules/meters.yaml             |
      | a start base of a world meter            | world/world.yaml            | SCHEMA            | meter_bases.dawn: meter_bases names 'dawn', but world carries no such meter from rules/meters.yaml                             |
      | a start base on a story                  | story/ending.yaml           | SCHEMA            | meter_bases.vigor: meter_bases names 'vigor', but story:ending carries no such meter from rules/meters.yaml                    |
      | a start base above base_cap              | cast/pc-rowan.yaml          | SCHEMA            | meter_bases.might: meter_bases sets 'might' to 41, outside min and base_cap                                                    |
      | a start note to nobody                   | world/world.yaml            | SCHEMA            | notes[0]: a note needs id, text, and to                                                                                        |
      | a start note to a stranger               | world/world.yaml            | SCHEMA            | notes[1].to[1]: to names 'ghost', which is not a cast member                                                                   |
      | a start note listed twice                | world/world.yaml            | SCHEMA            | note 'note_closing_chore' is listed twice                                                                                      |

  Scenario Outline: The tiles, exits and floor items of a pack fit its grids, and one where <phrase> does not
    Given a docks session
    When <from> in <file> becomes <to>
    And the operator runs spook check
    Then the command exits 1
    And the report names <file>
    And the report names "SCHEMA"
    And the report names "<phrase>"

    Examples:
      | file                          | from                                                               | to                                                                                                                                   | phrase                                                     |
      | "world/areas/loft.yaml"       | "grid:\n  size: [5, 4]\n"                                          | ""                                                                                                                                   | missing field 'grid'                                       |
      | "world/areas/loft.yaml"       | "size: [5, 4]"                                                     | "size: [0, 4]"                                                                                                                       | grid size is 0 by 4                                        |
      | "world/areas/loft.yaml"       | "size: [5, 4]"                                                     | "size: [5, 0]"                                                                                                                       | grid size is 5 by 0                                        |
      | "world/areas/loft.yaml"       | "size: [5, 4]"                                                     | "size: [65535, 65535]"                                                                                                               | grid size is 65535 by 65535                                |
      | "world/areas/loft.yaml"       | "size: [5, 4]"                                                     | "size: [5, 4]\n  tiles: [{ rect: [[0, 0], [5, 0]] }]"                                                                                | rect [[0, 0], [5, 0]] is outside the 5 by 4 grid           |
      | "world/areas/loft.yaml"       | "size: [5, 4]"                                                     | "size: [5, 4]\n  tiles: [{ rect: [[1, 0], [0, 0]] }]"                                                                                | rect [[1, 0], [0, 0]] has its corners swapped              |
      | "world/areas/loft.yaml"       | "size: [5, 4]"                                                     | "size: [5, 4]\n  tiles: [{ rect: [[0, 0], [0, 0]], collision_layers: [sound] }]"                                                     | unknown 'sound'; use one of movement                       |
      | "world/areas/loft.yaml"       | "size: [5, 4]"                                                     | "size: [5, 4]\n  tiles: [{ rect: [[0, 0], [4, 3]], collision_layers: [movement] }]"                                                  | every tile of the grid blocks movement                     |
      | "world/areas/loft.yaml"       | "- tile: [2, 0]"                                                   | "- tile: [5, 0]"                                                                                                                     | tile 5,0 is outside the grid                               |
      | "world/areas/gate_yard.yaml"  | "- tile: [2, 0]\n    to_area: loft"                                | "- tile: [1, 1]\n    to_area: loft"                                                                                                  | tile 1,1 blocks movement                                   |
      | "world/areas/loft.yaml"       | "to_tile: [2, 0]"                                                  | "to_tile: [6, 0]"                                                                                                                    | tile 6,0 is outside the grid                               |
      | "world/areas/loft.yaml"       | "to_tile: [2, 0]"                                                  | "to_tile: [1, 1]"                                                                                                                    | tile 1,1 blocks movement                                   |
      | "world/areas/loft.yaml"       | "to_tile: [2, 0]"                                                  | "to_tile: [2, 0]\n    to_rotation: up"                                                                                               | unknown 'up'; use one of n, ne                             |
      | "world/areas/loft.yaml"       | "- tile: [2, 0]"                                                   | "- id: ''\n    tile: [2, 0]"                                                                                                         | id is empty                                                |
      | "world/areas/loft.yaml"       | "name: Loft"                                                       | "name: Loft\nentry_tile: [0, 4]"                                                                                                     | tile 0,4 is outside the grid                               |
      | "world/areas/gate_yard.yaml"  | "name: Gate Yard"                                                  | "name: Gate Yard\nentry_tile: [1, 1]"                                                                                                | tile 1,1 blocks movement                                   |
      | "world/areas/docks_shop.yaml" | "exits:\n"                                                         | "exits:\n  - { tile: [1, 0], to_area: docks_street, to_tile: [2, 0] }\n"                                                             | exit id 'docks_shop.docks_street' is used twice            |
      | "world/areas/loft.yaml"       | "    tile: [2, 0]"                                                 | "    tile: [2, 4]"                                                                                                                   | tile 2,4 is outside the grid                               |
      | "world/areas/loft.yaml"       | "    tile: [2, 0]"                                                 | "    tile: [2, 0]\n    count: 0"                                                                                                     | count 0                                                    |
      | "world/areas/loft.yaml"       | "id: latch"                                                        | "id: ghost"                                                                                                                          | unknown item 'ghost'                                       |
      | "cast/briar.yaml"             | "position: [3, 0]\n"                                               | ""                                                                                                                                   | missing field 'position'                                   |
      | "cast/briar.yaml"             | "position: [3, 0]"                                                 | "position: [6, 0]"                                                                                                                   | tile 6,0 is outside the grid                               |
      | "cast/briar.yaml"             | "position: [3, 0]"                                                 | "position: [1, 1]"                                                                                                                   | tile 1,1 blocks movement                                   |
      | "cast/briar.yaml"             | "position: [3, 0]"                                                 | "position: [3, 0]\nrotation: up"                                                                                                     | unknown 'up'; use one of n, ne                             |
      | "cast/pc-rowan.yaml"          | "position: [2, 0]"                                                 | "position: [4, 1]"                                                                                                                   | tile 4,1 of 'docks_shop' is where 'aldric' starts          |
      | "world/world.yaml"            | "schema: world\n"                                                  | "schema: world\nmovement: { max_climb: -1 }\n"                                                                                       | not a valid u16                                            |
      | "state/save.yaml"             | "  briar:\n    position:\n      - 3"                               | "  briar:\n    position:\n      - 6"                                                                                                 | is on tile 6,0 of 'gate_yard', which is outside the grid   |
      | "state/save.yaml"             | "    - id: latch\n      tile:\n        - 2"                        | "    - id: latch\n      tile:\n        - 5"                                                                                          | tile 5,0                                                   |
      | "state/save.yaml"             | "    - id: latch"                                                  | "    - id: ghost"                                                                                                                    | ghost                                                      |
      | "world/areas/loft.yaml"       | "items:\n"                                                         | "items:\n  - { id: latch, tile: [2, 0] }\n"                                                                                          | item 'latch' is listed twice on tile 2,0                   |
      | "rules/verbs.yaml"            | "rules:\n"                                                         | "rules:\n  - { id: blink, when: { verb: blink, target: exit }, do: [{ move: {} }] }\n"                                               | move needs one of to or via                                |
      | "rules/verbs.yaml"            | "rules:\n"                                                         | "rules:\n  - { id: blink, when: { verb: blink, target: exit }, do: [{ move: { to: loft, via: target, teleport: true } }] }\n"        | move needs one of to or via                                |
      | "rules/verbs.yaml"            | "rules:\n"                                                         | "rules:\n  - { id: blink, when: { verb: blink, target: exit }, do: [{ move: { via: target, teleport: true } }] }\n"                  | a move via an exit takes no teleport, position or rotation |
      | "rules/verbs.yaml"            | "rules:\n"                                                         | "rules:\n  - { id: blink, when: { verb: blink, target: exit }, do: [{ move: { via: target, position: [0, 0] } }] }\n"                | a move via an exit takes no teleport, position or rotation |
      | "rules/verbs.yaml"            | "rules:\n"                                                         | "rules:\n  - { id: blink, when: { verb: blink, target: exit }, do: [{ move: { via: target, rotation: n } }] }\n"                     | a move via an exit takes no teleport, position or rotation |
      | "rules/verbs.yaml"            | "rules:\n"                                                         | "rules:\n  - { id: blink, when: { verb: blink, target: tile }, do: [{ move: { via: target } }] }\n"                                  | but its target is tile                                     |
      | "rules/verbs.yaml"            | "rules:\n"                                                         | "rules:\n  - { id: blink, when: { verb: blink, target: exit }, do: [{ move: { to: target } }] }\n"                                   | but its target is exit                                     |
      | "rules/verbs.yaml"            | "rules:\n"                                                         | "rules:\n  - { id: blink, when: { verb: blink, target: tile }, do: [{ move: { to: target, position: [0, 0] } }] }\n"                 | a move with no teleport takes only to: target              |
      | "rules/verbs.yaml"            | "rules:\n"                                                         | "rules:\n  - { id: blink, when: { verb: blink, target: tile }, do: [{ move: { to: target, rotation: n } }] }\n"                      | a move with no teleport takes only to: target              |
      | "rules/verbs.yaml"            | "rules:\n"                                                         | "rules:\n  - { id: blink, when: { verb: blink }, do: [{ move: { to: loft } }] }\n"                                                   | a move with no teleport takes only to: target              |
      | "rules/verbs.yaml"            | "rules:\n"                                                         | "rules:\n  - { id: blink, when: { verb: blink }, do: [{ move: { to: here, teleport: true } }] }\n"                                   | a teleport to here needs position                          |
      | "rules/verbs.yaml"            | "rules:\n"                                                         | "rules:\n  - { id: blink, when: { verb: blink, target: tile }, do: [{ move: { to: target, position: [0, 0], teleport: true } }] }\n" | a teleport to target takes no position                     |
      | "rules/verbs.yaml"            | "rules:\n"                                                         | "rules:\n  - { id: blink, when: { verb: blink }, do: [{ move: { to: loft, rotation: up, teleport: true } }] }\n"                     | unknown 'up'; use one of n, ne                             |
      | "rules/verbs.yaml"            | "rules:\n"                                                         | "rules:\n  - { id: blink, when: { verb: blink }, do: [{ item: { of: area:loft, id: latch, add: 1 } }] }\n"                           | an item effect of an area needs tile: [x, y]               |
      | "rules/verbs.yaml"            | "rules:\n"                                                         | "rules:\n  - { id: blink, when: { verb: blink }, do: [{ move: { to: here, position: [40, 0], teleport: true } }] }\n"                | tile 40,0 is outside every area's grid                     |
      | "world/areas/gate_yard.yaml"  | "rules:\n"                                                         | "rules:\n  - { id: blink, when: { verb: blink }, do: [{ move: { to: here, position: [1, 1], teleport: true } }] }\n"                 | tile 1,1 blocks movement                                   |
      | "rules/verbs.yaml"            | "rules:\n"                                                         | "rules:\n  - { id: blink, when: { verb: blink }, if: [{ tile_tag: { of: briar, tag: ruts } }], do: [] }\n"                           | tile_tag reads the tile of self or target only             |
      | "rules/verbs.yaml"            | "rules:\n"                                                         | "rules:\n  - { id: blink, when: { verb: blink, target: tile }, if: [{ line_clear: { layer: movement } }], do: [] }\n"                | line_clear reads layer sight or projectiles, not movement  |
      | "rules/verbs.yaml"            | "rules:\n"                                                         | "rules:\n  - { id: blink, when: { verb: blink }, do: [{ item: { of: self, tile: [0, 0], id: latch, add: 1 } }] }\n"                  | an item effect takes tile only with of: area:<id>          |
      | "state/save.yaml"             | "  rowan:\n    position:\n      - 2\n      - 0\n    rotation: s\n" | ""                                                                                                                                   | actor 'rowan' has no transform                             |
      | "state/save.yaml"             | "  briar:\n    position:\n      - 3\n      - 0"                    | "  briar:\n    position:\n      - 1\n      - 1"                                                                                      | tile 1,1 of 'gate_yard', which blocks movement             |
      | "state/save.yaml"             | "    - id: latch\n"                                                | "    - id: latch\n      tile:\n        - 2\n        - 0\n      count: 1\n    - id: latch\n"                                          | floor item 'latch' is listed twice on tile 2,0             |

  Scenario: An item may lie on a tile that blocks movement
    Given a docks session
    When "exits:\n" in "world/areas/gate_yard.yaml" becomes "items: [{ id: latch, tile: [1, 1] }]\nexits:\n"
    And the save is matched to the pack
    And the operator runs spook check
    Then the command exits 0

  Scenario Outline: A rule that names an unknown entity or watches two kinds of change is refused
    Given a docks session
    When a story file holds the rule "<rule>"
    And the save is matched to the pack
    And the operator runs spook check
    Then the command exits 1
    And the report names "<phrase>"
    When the operator runs spook check --json
    Then the JSON array is one diagnostic code "SCHEMA" file "story/watch.yaml" path "<path>"

    Examples:
      | rule                                                                                            | path          | phrase                                                           |
      | when: { verb: press }, if: [{ flag: { of: ghost, id: lit, is: true } }]                         | rules[0]      | rule 'watch' names 'ghost', which is not an entity               |
      | when: { verb: press }, if: [{ not: { meter: { of: area:ghost, id: vigor, op: <, value: 1 } } }] | rules[0]      | rule 'watch' names 'area:ghost', which is not an entity          |
      | when: { verb: press }, if: [{ at: { subject: ghost, area: loft } }]                             | rules[0]      | rule 'watch' names 'ghost', which is not an entity               |
      | when: { verb: press }, if: [{ at: { subject: self, area: ghost } }]                             | rules[0]      | rule 'watch' names 'area:ghost', which is not an entity          |
      | when: { verb: press }, do: [{ move: { to: loft, position: [5, 0], teleport: true } }]           | rules[0]      | tile 5,0 is outside the grid                                     |
      | when: { verb: press }, do: [{ item: { of: area:loft, tile: [0, 4], id: latch, add: 1 } }]       | rules[0]      | tile 0,4 is outside the grid                                     |
      | when: { change: { arrive: ghost } }                                                             | rules[0]      | rule 'watch' names 'area:ghost', which is not an entity          |
      | when: { change: { arrive: loft, subject: ghost } }                                              | rules[0]      | rule 'watch' names 'ghost', which is not an entity               |
      | when: { change: { leave: ghost } }                                                              | rules[0]      | rule 'watch' names 'area:ghost', which is not an entity          |
      | when: { verb: press }, do: [{ flag: { of: story:ghost, id: lit, value: true } }]                | rules[0]      | rule 'watch' names 'story:ghost', which is not an entity         |
      | when: { verb: press }, do: [{ meter: { of: area:ghost, id: vigor, add: 1 } }]                   | rules[0]      | rule 'watch' names 'area:ghost', which is not an entity          |
      | when: { verb: press }, do: [{ meter: { of: self, id: vigor, add: area:ghost.vigor } }]          | rules[0]      | expression names 'area:ghost', which is not an entity            |
      | when: { verb: press }, do: [{ move: { to: ghost, teleport: true } }]                            | rules[0]      | rule 'watch' names 'area:ghost', which is not an entity          |
      | when: { verb: press }, do: [{ show: { to: ghost, text: Boo. } }]                                | rules[0]      | rule 'watch' names 'ghost', which is not an entity               |
      | when: { verb: press }, do: [{ note: { id: boo, to: [mira, ghost], text: Boo. } }]               | rules[0]      | rule 'watch' names 'ghost', which is not an entity               |
      | when: { verb: press }, do: [{ note: { id: boo, to: [mira], area: ghost, text: Boo. } }]         | rules[0]      | rule 'watch' names 'area:ghost', which is not an entity          |
      | when: { change: { leave: loft, flag: lit, becomes: true } }                                     | rules[0].when | a change watches only one of arrive, leave, meter, flag, or item |
      | when: { change: { meter: vigor, crosses: <=0, item: tonic, gained: true } }                     | rules[0].when | a change watches only one of arrive, leave, meter, flag, or item |

  Scenario Outline: Two diagnostics are both reported
    Given a docks session
    When the copy is broken by "<first break>"
    And the copy is broken by "<second break>"
    And the operator runs spook check
    Then the command exits 1
    And the report names "<first named text>"
    And the report names "<second named text>"
    And stdout is empty
    And the pack bytes are unchanged

    Examples:
      | first break                              | first named text                 | second break                     | second named text           |
      | missing when                             | rules/verbs.yaml                 | exit to an unknown area          | world/areas/docks_shop.yaml |
      | an unknown rule item                     | rules/verbs.yaml                 | a start base of an unknown meter | cast/pc-rowan.yaml          |
      | two bad meter adds in the wait rule's do | expression '2 *' is not a number | a verb named say                 | 'say' is a built-in command |

  Scenario: A broken pack prints JSON diagnostics
    Given a docks session
    When the copy is broken by "missing meters"
    And the operator runs spook check --json
    Then the command exits 1
    And stdout is a JSON array of diagnostics
    And a JSON diagnostic has code "NOT_IN_SPEC" file "rules/meters.yaml" path "schema" and null line and column
    And stderr is empty
    And the pack bytes are unchanged

  Scenario Outline: A component on an entity that is not spawned is refused
    Given a docks session
    When the save gives flag lit to <entity>
    And the operator runs spook check --json
    Then the command exits 1
    And the JSON array is one diagnostic code "SCHEMA" file "state/save.yaml" path "flags.<entity>"

    Examples:
      | entity        |
      | nobody        |
      | area:nowhere  |
      | story:nowhere |

  Scenario: JSON diagnostics stay in the same order
    Given a docks session
    When the copy is broken by "missing when"
    And the copy is broken by "exit to an unknown area"
    And the operator runs spook check --json
    Then the command exits 1
    And stdout is a JSON array of diagnostics
    And the JSON diagnostics are ordered by file, line, and path
    When the operator runs spook check --json again
    Then stdout matches the earlier JSON
    And stderr is empty
    And the pack bytes are unchanged

  Scenario: An unreachable area is a warning and the check still exits 0
    Given a docks session
    When the wheel shed's exit is removed
    And the save is matched to the pack
    And the operator runs spook check
    Then the command exits 0
    And the report names "WARNING"
    And the report names "world/areas: wheel_shed: area 'wheel_shed' has no way in"
    And stdout is empty
    When the operator runs spook check --json
    Then the command exits 0
    And stdout is a JSON array of diagnostics
    And a JSON diagnostic has code "WARNING" file "world/areas" path "wheel_shed" and null line and column
    And stderr is empty

  Scenario Outline: Teleport in verbs.yaml is a warning and the check still exits 0
    Given a docks session
    When travel in verbs.yaml teleports <timing>
    And the save is matched to the pack
    And the operator runs spook check
    Then the command exits 0
    And the report names "WARNING"
    And the report names "teleports"
    And stdout is empty
    When the operator runs spook check --json
    Then the command exits 0
    And stdout is a JSON array of diagnostics
    And a JSON diagnostic has code "WARNING" file "rules/verbs.yaml" path "rules[2]" and null line and column
    And stderr is empty

    Examples:
      | timing                  |
      | at once                 |
      | inside a nested attempt |

  Scenario Outline: A flag <reader> names that no rule or flags list sets and no save holds is a warning
    Given a docks session
    When <reader> names flag "sealed", which no rule sets
    And the save is matched to the pack
    And the operator runs spook check
    Then the command exits 0
    And the report names "WARNING"
    And the report names "flag 'sealed', which no rule or flags list sets and no save holds"
    When the operator runs spook check --json
    Then the JSON array is one diagnostic code "WARNING" file "<file>" path "<path>"
    When <setter> gives rowan the flag "sealed"
    And the save is matched to the pack
    And the operator runs spook check --json
    Then the command exits 0
    And stdout says "[]"

    Examples:
      | reader                | file                  | path                 | setter            |
      | a verb's if           | rules/verbs.yaml      | rules[9].if          | the save          |
      | an exit's revealed_by | world/areas/loft.yaml | exits[1].revealed_by | the save          |
      | a change rule's when  | story/watch.yaml      | rules[0].when        | the save          |
      | a verb's if           | rules/verbs.yaml      | rules[9].if          | rowan's cast file |

  Scenario: A long gm_brief is a warning and the check still exits 0
    Given a docks session
    When the pack's gm_brief runs to 1001 characters
    And the operator runs spook check
    Then the command exits 0
    And the report names "WARNING"
    And the report names "gm_brief"
    And the report names "1000 characters"
    And the report names "tone"
    And stdout is empty
    When the operator runs spook check --json
    Then the command exits 0
    And the JSON array is one diagnostic code "WARNING" file "pack.yaml" path "gm_brief"
    And stderr is empty

  Scenario: A pack with a broken asset does not start
    Given a docks session
    When the copy is broken by "a missing sprite sheet file"
    Then the host refuses to start with assets/actors/rowan.png
