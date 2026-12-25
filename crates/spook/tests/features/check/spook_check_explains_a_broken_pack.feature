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
      | breakage                                 | file                         | code              | phrase                                                                                                                               |
      | missing when                             | rules/verbs.yaml             | SCHEMA            | missing field 'when'                                                                                                                 |
      | unknown field                            | rules/verbs.yaml             | SCHEMA            | unknown field                                                                                                                        |
      | duplicate verb                           | rules/verbs.yaml             | SCHEMA            | listed twice                                                                                                                         |
      | unknown format tag                       | rules/verbs.yaml             | SCHEMA            | does not use                                                                                                                         |
      | missing meters                           | rules/meters.yaml            | NOT_IN_SPEC       | missing                                                                                                                              |
      | zero commit_every                        | pack.yaml                    | SCHEMA            | commit_every is 0                                                                                                                    |
      | zero checkpoint_every                    | pack.yaml                    | SCHEMA            | checkpoint_every is 0                                                                                                                |
      | gm_notes in pack.yaml                    | pack.yaml                    | SCHEMA            | unknown field 'gm_notes'                                                                                                             |
      | meter min above base_cap                 | rules/meters.yaml            | SCHEMA            | min above base_cap                                                                                                                   |
      | meter base_cap above max                 | rules/meters.yaml            | SCHEMA            | base_cap above max                                                                                                                   |
      | meter base outside its range             | rules/meters.yaml            | SCHEMA            | base outside min and base_cap                                                                                                        |
      | unknown meter key                        | rules/meters.yaml            | SCHEMA            | meters.yaml:4: unknown field 'kind'                                                                                                  |
      | pack_rev mismatch                        | state/save.yaml              | PACK_REV_MISMATCH | pack_rev                                                                                                                             |
      | a control type with two keys             | state/save.yaml              | SCHEMA            | two keys where one belongs                                                                                                           |
      | an empty tags key                        | world/items/latch.yaml       | SCHEMA            | or write [] for none                                                                                                                 |
      | an empty modifiers key                   | state/save.yaml              | SCHEMA            | or write {} for none                                                                                                                 |
      | exit to an unknown place                 | world/map.yaml               | SCHEMA            | not a place                                                                                                                          |
      | two paths with one id                    | world/map.yaml               | SCHEMA            | path id 'docks_shop.docks_street' is used twice                                                                                      |
      | a dotted path id                         | world/map.yaml               | SCHEMA            | path id 'shop.stairs' is not one word                                                                                                |
      | exits in a place file                    | world/places/docks_shop.yaml | SCHEMA            | unknown field 'exits'                                                                                                                |
      | a path with no arrow                     | world/map.yaml               | SCHEMA            | -> or <->                                                                                                                            |
      | missing map                              | world/map.yaml               | NOT_IN_SPEC       | missing                                                                                                                              |
      | a target alias                           | rules/verbs.yaml             | SCHEMA            | not a target kind                                                                                                                    |
      | a verb named look                        | rules/verbs.yaml             | SCHEMA            | 'look' is a built-in command                                                                                                         |
      | a verb named say                         | rules/verbs.yaml             | SCHEMA            | 'say' is a built-in command                                                                                                          |
      | a rule with id say                       | rules/verbs.yaml             | SCHEMA            | a rule id is empty or is say                                                                                                         |
      | flags under idle                         | cast/pc-rowan.yaml           | SCHEMA            | unknown field                                                                                                                        |
      | a cast role named kind                   | cast/pc-rowan.yaml           | SCHEMA            | unknown field 'kind'                                                                                                                 |
      | idle maybe                               | world/world.yaml             | SCHEMA            | not on or off                                                                                                                        |
      | empty idle                               | world/world.yaml             | SCHEMA            | world.yaml:3: this YAML could not be read                                                                                            |
      | zero round interval                      | world/world.yaml             | SCHEMA            | round_every_real_seconds                                                                                                             |
      | zero idle ticks                          | world/world.yaml             | SCHEMA            | idle_ticks_per_round                                                                                                                 |
      | a zero-tick cycle                        | world/world.yaml             | SCHEMA            | cycle day is 0                                                                                                                       |
      | a cycle past its length                  | cast/mira.yaml               | SCHEMA            | cycle bound is not below cycle day                                                                                                   |
      | an unknown cycle                         | cast/mira.yaml               | SCHEMA            | no cycle tide                                                                                                                        |
      | world as an actor                        | world/places/gate_yard.yaml  | SCHEMA            | 'world' is not an actor                                                                                                              |
      | target on a verb with none               | rules/verbs.yaml             | SCHEMA            | in of:, but its target is none                                                                                                       |
      | a meter on an item verb's target         | rules/verbs.yaml             | SCHEMA            | in of:, but its target is item                                                                                                       |
      | a meter on a travel verb's target        | rules/verbs.yaml             | SCHEMA            | in of:, but its target is path                                                                                                       |
      | a travel verb's target flag besides open | rules/verbs.yaml             | SCHEMA            | a path carries only the flag 'open'                                                                                                  |
      | id: target with no target                | rules/verbs.yaml             | SCHEMA            | in id:, but its target is none                                                                                                       |
      | a save by target with none               | rules/verbs.yaml             | SCHEMA            | in by:, but its target is none                                                                                                       |
      | target on an exit                        | world/map.yaml               | SCHEMA            | but an exit has no target                                                                                                            |
      | an unknown place in a path's if          | world/map.yaml               | SCHEMA            | path 'docks_shop.docks_street' names 'place:ghost', which is not an entity                                                           |
      | a meter on the wrong actor               | cast/bram.yaml               | SCHEMA            | only mira carries meter 'shop_day'                                                                                                   |
      | a cast meter that is global              | cast/mira.yaml               | SCHEMA            | meter 'vigor' is already in rules/meters.yaml                                                                                        |
      | a meter its actor lacks                  | cast/mira.yaml               | SCHEMA            | mira carries no meter 'dawn'                                                                                                         |
      | self in a world change rule              | story/tide.yaml              | SCHEMA            | rule 'mark' watches a world change, which has no self                                                                                |
      | self in a world change rule's number     | story/tide.yaml              | SCHEMA            | rule 'mark' watches a world change, which has no self                                                                                |
      | an attempt in a world change rule        | story/tide.yaml              | SCHEMA            | rule 'mark' watches a world change, which has no self                                                                                |
      | a show with no to                        | rules/verbs.yaml             | SCHEMA            | rule 'ring' has a show with no to                                                                                                    |
      | a show to a named actor on an arrival    | story/greet.yaml             | TRIGGER_LEAK      | leak                                                                                                                                 |
      | max_stacks 0                             | rules/modifiers.yaml         | SCHEMA            | max_stacks below 1                                                                                                                   |
      | a modifier of no meter                   | rules/modifiers.yaml         | SCHEMA            | meter 'warmth'                                                                                                                       |
      | a modifier for 0 ticks                   | rules/verbs.yaml             | SCHEMA            | a modifier effect has ticks below 1                                                                                                  |
      | a modifier listed twice                  | rules/modifiers.yaml         | SCHEMA            | modifiers.yaml:6: modifier 'fatigue' is listed twice                                                                                 |
      | an undefined modifier                    | rules/verbs.yaml             | SCHEMA            | modifier 'scorch', which is not in rules/modifiers.yaml                                                                              |
      | a story meter the world declares         | story/ending.yaml            | SCHEMA            | meter 'dawn' is already in world/meters.yaml                                                                                         |
      | a story meter a cast declares            | story/ending.yaml            | SCHEMA            | already declared in another cast, place or story file                                                                                |
      | a story meter on the wrong story         | story/prologue.yaml          | SCHEMA            | but only story:ending carries meter 'dread'                                                                                          |
      | an undeclared place meter                | rules/verbs.yaml             | SCHEMA            | place:docks_street carries no meter 'light'                                                                                          |
      | a repeated story id                      | story/later.yaml             | SCHEMA            | story 'ending' is already defined                                                                                                    |
      | an empty story id                        | story/ending.yaml            | SCHEMA            | id is empty                                                                                                                          |
      | a walker on a missing exit               | state/save.yaml              | SCHEMA            | 'path:docks_shop.ladder', which does not exist                                                                                       |
      | a verb named cancel                      | rules/verbs.yaml             | SCHEMA            | 'cancel' is a built-in command                                                                                                       |
      | a saved item with no definition          | state/save.yaml              | SCHEMA            | unknown item 'ghost'                                                                                                                 |
      | an unknown rule item                     | rules/verbs.yaml             | SCHEMA            | rules[8]: unknown item 'ghost'                                                                                                       |
      | an item effect on a story                | rules/verbs.yaml             | SCHEMA            | item 'tonic', but story:ending cannot carry items                                                                                    |
      | an item effect on a path                 | rules/verbs.yaml             | SCHEMA            | item 'tonic', but path:stairs cannot carry items                                                                                     |
      | partial_at without partial               | rules/verbs.yaml             | SCHEMA            | without a partial                                                                                                                    |
      | partial without partial_at               | rules/verbs.yaml             | SCHEMA            | without partial_at                                                                                                                   |
      | partial_at above success_at              | rules/verbs.yaml             | SCHEMA            | at or above success_at                                                                                                               |
      | partial without an attempt               | rules/verbs.yaml             | SCHEMA            | verbs.yaml:89: rule 'press' lists an outcome without                                                                                 |
      | a miss without success                   | rules/verbs.yaml             | SCHEMA            | verbs.yaml:89: rule 'press' has an attempt without                                                                                   |
      | a change rule with a cooldown            | story/ending.yaml            | SCHEMA            | ending.yaml:4: rule 'lane_clear' has a cost, start                                                                                   |
      | a nested partial_at without partial      | rules/verbs.yaml             | SCHEMA            | rule 'press' sets partial_at without a partial list                                                                                  |
      | a cast id world                          | cast/world.yaml              | SCHEMA            | id world names another kind of entity                                                                                                |
      | a cast id place:x                        | cast/x.yaml                  | SCHEMA            | id place:x names another kind of entity                                                                                              |
      | a cast id bob:                           | cast/bob.yaml                | SCHEMA            | id bob: contains ':', which                                                                                                          |
      | a saved actor world                      | state/save.yaml              | SCHEMA            | the world cannot have control_types                                                                                                  |
      | a saved actor x:                         | state/save.yaml              | SCHEMA            | 'x:' is not an entity id                                                                                                             |
      | a save with no entity_ids                | state/save.yaml              | SCHEMA            | entity_ids does not list world                                                                                                       |
      | entity_ids without world                 | state/save.yaml              | SCHEMA            | entity_ids does not list world                                                                                                       |
      | a spawned place the pack lacks           | state/save.yaml              | SCHEMA            | place:cellar is in entity_ids, but the pack does not define it                                                                       |
      | a story file added before round 1        | state/save.yaml              | SCHEMA            | story:later is not in entity_ids                                                                                                     |
      | a spawned actor with no position         | state/save.yaml              | SCHEMA            | actor 'rowan' has no position                                                                                                        |
      | a spawned actor with no control type     | state/save.yaml              | SCHEMA            | actor 'rowan' has no control type                                                                                                    |
      | equipment in an unknown slot             | world/items/latch.yaml       | SCHEMA            | unknown 'belt'; use one of legs, body, head, weapon, amulet                                                                          |
      | a missing sprite sheet file              | assets/manifest.yaml         | SCHEMA            | actors.rowan.sprite_sheet: assets/actors/rowan.png is missing                                                                        |
      | a save with equipment in another slot    | state/save.yaml              | SCHEMA            | actor 'rowan' has 'latch' in slot 'body', which is not its slot                                                                      |
      | a missing portrait                       | assets/manifest.yaml         | SCHEMA            | actors.rowan.portrait: assets/actors/rowan_portrait.png is missing                                                                   |
      | a missing asset manifest                 | assets/manifest.yaml         | NOT_IN_SPEC       | assets/manifest.yaml is missing; add assets/manifest.yaml                                                                            |
      | a place with no scene                    | world/places/loft.yaml       | SCHEMA            | missing field 'scene'; add 'scene'                                                                                                   |
      | an actor with no sprite sheet            | assets/manifest.yaml         | SCHEMA            | actors.wren: actor 'wren' has no sprite sheet; add the actor and its sprite sheet                                                    |
      | assets too large together                | assets/manifest.yaml         | SCHEMA            | bytes together, over 267386880; make the files smaller, or name fewer                                                                |
      | a scene that is no glTF                  | world/places/docks_shop.yaml | SCHEMA            | docks_shop.glb is not a whole binary glTF 2.0 file                                                                                   |
      | a missing scene file                     | world/places/docks_shop.yaml | SCHEMA            | scene: world/places/docks_shop.glb is missing                                                                                        |
      | a sprite sheet path outside the pack     | assets/manifest.yaml         | SCHEMA            | the path 'assets/../../rowan.png' leaves the pack                                                                                    |
      | a scene path outside the pack            | world/places/docks_shop.yaml | SCHEMA            | the path 'world/places/../../../shop.glb' leaves the pack                                                                            |
      | a scene in glTF 1.0                      | world/places/docks_shop.yaml | SCHEMA            | docks_shop.glb is not a whole binary glTF 2.0 file                                                                                   |
      | a scene cut short                        | world/places/docks_shop.yaml | SCHEMA            | docks_shop.glb is not a whole binary glTF 2.0 file                                                                                   |
      | a sprite sheet that is no PNG            | assets/manifest.yaml         | SCHEMA            | equipment.latch: assets/equipment/latch.png is not a PNG                                                                             |
      | a sprite sheet too narrow for its frames | assets/manifest.yaml         | SCHEMA            | rowan.png is 5x5, which does not hold 6 frames across and 5 directions down                                                          |
      | a sprite sheet with too few rows         | assets/manifest.yaml         | SCHEMA            | rowan.png is 5x5, which does not hold 5 frames across and 8 directions down                                                          |
      | a missing animation                      | assets/manifest.yaml         | SCHEMA            | the animations are [attack, hit, idle, walk]                                                                                         |
      | an animation of its own                  | assets/manifest.yaml         | SCHEMA            | the animations are [attack, dance, hit, idle, ko, walk]                                                                              |
      | an animation with no frames              | assets/manifest.yaml         | SCHEMA            | an animation has 0 frames or 0 fps                                                                                                   |
      | a sprite sheet with 4 directions         | assets/manifest.yaml         | SCHEMA            | directions is 4; write 5 or 8                                                                                                        |
      | a sprite sheet for a slotless item       | assets/manifest.yaml         | SCHEMA            | equipment.tonic: item 'tonic' has no equipment_slot that is drawn                                                                    |
      | a sprite sheet for an amulet             | assets/manifest.yaml         | SCHEMA            | equipment.latch: item 'latch' has no equipment_slot that is drawn                                                                    |
      | a sprite sheet for an unknown item       | assets/manifest.yaml         | SCHEMA            | unknown item 'ghost'                                                                                                                 |
      | a sprite sheet for an unknown actor      | assets/manifest.yaml         | SCHEMA            | unknown actor 'ghost'                                                                                                                |
      | an unknown start item                    | cast/pc-rowan.yaml           | SCHEMA            | items.ghost: unknown item 'ghost'                                                                                                    |
      | an items list on a path                  | world/map.yaml               | SCHEMA            | unknown field 'items'                                                                                                                |
      | an items list on a story                 | story/ending.yaml            | SCHEMA            | unknown field 'items'                                                                                                                |
      | an items list on the world               | world/world.yaml             | SCHEMA            | unknown field 'items'                                                                                                                |
      | a cast place that is no place            | cast/pc-rowan.yaml           | SCHEMA            | place: place names 'nowhere', which is not a place                                                                                   |
      | a note place that is no place            | world/world.yaml             | SCHEMA            | notes[1].place: place names 'nowhere', which is not a place                                                                          |
      | a cast file with no place                | cast/pc-rowan.yaml           | SCHEMA            | missing field 'place'                                                                                                                |
      | a start item count of 0                  | world/places/wheel_shed.yaml | SCHEMA            | items.chock: item 'chock' has count 0                                                                                                |
      | a start flag busy                        | world/world.yaml             | SCHEMA            | flags[0]: flag id busy is not a flag                                                                                                 |
      | a path start flag besides open           | world/map.yaml               | SCHEMA            | paths[1].flags[0]: path:stairs names flag 'sealed', but a path carries only the flag 'open'                                          |
      | a start flag on a path with no if        | world/map.yaml               | SCHEMA            | paths[0].flags[0]: path:docks_shop.docks_street names flag 'open', but path:docks_shop.docks_street has no if                        |
      | a start flag listed twice                | world/places/loft.yaml       | SCHEMA            | flags[1]: flag 'dusty' is listed twice                                                                                               |
      | a start base of an unknown meter         | cast/pc-rowan.yaml           | SCHEMA            | meter_bases.ghost: meter_bases names 'ghost', but rowan carries no such meter from rules/meters.yaml                                 |
      | a start base of the actor's own meter    | cast/pc-rowan.yaml           | SCHEMA            | meter_bases.assassination_debt: meter_bases names 'assassination_debt', but rowan carries no such meter from rules/meters.yaml       |
      | a start base of a place's own meter      | world/places/docks_shop.yaml | SCHEMA            | meter_bases.comfort: meter_bases names 'comfort', but place:docks_shop carries no such meter from rules/meters.yaml                  |
      | a start base of a world meter            | world/world.yaml             | SCHEMA            | meter_bases.dawn: meter_bases names 'dawn', but world carries no such meter from rules/meters.yaml                                   |
      | a start base on a path                   | world/map.yaml               | SCHEMA            | paths[0].meter_bases.vigor: meter_bases names 'vigor', but path:docks_shop.docks_street carries no such meter from rules/meters.yaml |
      | a start base on a story                  | story/ending.yaml            | SCHEMA            | meter_bases.vigor: meter_bases names 'vigor', but story:ending carries no such meter from rules/meters.yaml                          |
      | a start base above base_cap              | cast/pc-rowan.yaml           | SCHEMA            | meter_bases.might: meter_bases sets 'might' to 41, outside min and base_cap                                                          |
      | a start note to nobody                   | world/world.yaml             | SCHEMA            | notes[0]: a note needs id, text, and to                                                                                              |
      | a start note to a stranger               | world/world.yaml             | SCHEMA            | notes[1].to[1]: to names 'ghost', which is not a cast member                                                                         |
      | a start note listed twice                | world/world.yaml             | SCHEMA            | note 'note_closing_chore' is listed twice                                                                                            |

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
      | rule                                                                                             | path          | phrase                                                           |
      | when: { verb: press }, if: [{ flag: { of: ghost, id: lit, is: true } }]                          | rules[0]      | rule 'watch' names 'ghost', which is not an entity               |
      | when: { verb: press }, if: [{ not: { meter: { of: place:ghost, id: vigor, op: <, value: 1 } } }] | rules[0]      | rule 'watch' names 'place:ghost', which is not an entity         |
      | when: { verb: press }, if: [{ at: { subject: ghost, place: loft } }]                             | rules[0]      | rule 'watch' names 'ghost', which is not an entity               |
      | when: { verb: press }, if: [{ at: { subject: self, place: ghost } }]                             | rules[0]      | rule 'watch' names 'place:ghost', which is not an entity         |
      | when: { verb: press }, if: [{ at: { subject: self, place: path:ghost } }]                        | rules[0]      | rule 'watch' names 'path:ghost', which is not an entity          |
      | when: { change: { arrive: ghost } }                                                              | rules[0]      | rule 'watch' names 'place:ghost', which is not an entity         |
      | when: { change: { arrive: loft, subject: ghost } }                                               | rules[0]      | rule 'watch' names 'ghost', which is not an entity               |
      | when: { change: { leave: ghost } }                                                               | rules[0]      | rule 'watch' names 'place:ghost', which is not an entity         |
      | when: { verb: press }, do: [{ flag: { of: story:ghost, id: lit, value: true } }]                 | rules[0]      | rule 'watch' names 'story:ghost', which is not an entity         |
      | when: { verb: press }, do: [{ meter: { of: place:ghost, id: vigor, add: 1 } }]                   | rules[0]      | rule 'watch' names 'place:ghost', which is not an entity         |
      | when: { verb: press }, do: [{ meter: { of: self, id: vigor, add: place:ghost.vigor } }]          | rules[0]      | expression names 'place:ghost', which is not an entity           |
      | when: { verb: press }, do: [{ move: { to: ghost, teleport: true } }]                             | rules[0]      | rule 'watch' names 'place:ghost', which is not an entity         |
      | when: { verb: press }, do: [{ move: { via: ghost } }]                                            | rules[0]      | rule 'watch' names 'path:ghost', which is not an entity          |
      | when: { verb: press }, do: [{ show: { to: ghost, text: Boo. } }]                                 | rules[0]      | rule 'watch' names 'ghost', which is not an entity               |
      | when: { verb: press }, do: [{ note: { id: boo, to: [mira, ghost], text: Boo. } }]                | rules[0]      | rule 'watch' names 'ghost', which is not an entity               |
      | when: { verb: press }, do: [{ note: { id: boo, to: [mira], place: ghost, text: Boo. } }]         | rules[0]      | rule 'watch' names 'place:ghost', which is not an entity         |
      | when: { change: { leave: loft, flag: lit, becomes: true } }                                      | rules[0].when | a change watches only one of arrive, leave, meter, flag, or item |
      | when: { change: { meter: vigor, crosses: <=0, item: tonic, gained: true } }                      | rules[0].when | a change watches only one of arrive, leave, meter, flag, or item |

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
      | missing when                             | rules/verbs.yaml                 | exit to an unknown place         | world/map.yaml              |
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
      | place:nowhere |
      | path:nowhere  |
      | story:nowhere |

  Scenario: JSON diagnostics stay in the same order
    Given a docks session
    When the copy is broken by "missing when"
    And the copy is broken by "exit to an unknown place"
    And the operator runs spook check --json
    Then the command exits 1
    And stdout is a JSON array of diagnostics
    And the JSON diagnostics are ordered by file, line, and path
    When the operator runs spook check --json again
    Then stdout matches the earlier JSON
    And stderr is empty
    And the pack bytes are unchanged

  Scenario: An unreachable place is a warning and the check still exits 0
    Given a docks session
    When the wheel shed's exit is removed
    And the save is matched to the pack
    And the operator runs spook check
    Then the command exits 0
    And the report names "WARNING"
    And the report names "world/places: wheel_shed: place 'wheel_shed' has no path"
    And stdout is empty
    When the operator runs spook check --json
    Then the command exits 0
    And stdout is a JSON array of diagnostics
    And a JSON diagnostic has code "WARNING" file "world/places" path "wheel_shed" and null line and column
    And stderr is empty

  Scenario Outline: Teleport in verbs.yaml is a warning and the check still exits 0
    Given a docks session
    When travel in verbs.yaml teleports <walk>
    And the save is matched to the pack
    And the operator runs spook check
    Then the command exits 0
    And the report names "WARNING"
    And the report names "teleports"
    And stdout is empty
    When the operator runs spook check --json
    Then the command exits 0
    And stdout is a JSON array of diagnostics
    And a JSON diagnostic has code "WARNING" file "rules/verbs.yaml" path "rules[1]" and null line and column
    And stderr is empty

    Examples:
      | walk                    |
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
      | reader                | file             | path                 | setter            |
      | a verb's if           | rules/verbs.yaml | rules[8].if          | the save          |
      | an exit's revealed_by | world/map.yaml   | paths[7].revealed_by | the save          |
      | a change rule's when  | story/watch.yaml | rules[0].when        | the save          |
      | a verb's if           | rules/verbs.yaml | rules[8].if          | rowan's cast file |

  Scenario: A change rule that watches an exit's open passes check
    Given a docks session
    When a change rule's when names flag "open", which no rule sets
    And the save is matched to the pack
    And the operator runs spook check --json
    Then the command exits 0
    And stdout says "[]"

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
