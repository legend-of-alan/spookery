Feature: Moves and travel follow the grid

  Scenario Outline: A move goes one tile and turns the actor the way they step
    Given harbormouse stands at <from> in gate_yard
    When Harbormouse types "move <to>"
    Then harbormouse stands at <to> in gate_yard, facing <rotation>

    Examples:
      | from | to  | rotation |
      | 4,3  | 4,2 | n        |
      | 4,3  | 5,2 | ne       |
      | 4,3  | 5,3 | e        |
      | 4,3  | 5,4 | se       |
      | 4,3  | 4,4 | s        |
      | 4,3  | 3,4 | sw       |
      | 4,3  | 3,3 | w        |
      | 4,3  | 3,2 | nw       |
      | 2,1  | 1,0 | nw       |

  Scenario: A drop of any height is a step
    Given harbormouse stands at 3,1 in gate_yard
    When Harbormouse types "move 4,1"
    Then harbormouse stands at 4,1 in gate_yard, facing e

  Scenario: A rise of max_climb is a step
    Given the pack's max_climb is 2
    And harbormouse stands at 2,1 in gate_yard
    When Harbormouse types "move 3,1"
    Then harbormouse stands at 3,1 in gate_yard, facing e

  Scenario Outline: A move that <why> is refused, and the actor stays
    Given harbormouse is claimed and stands at <from> in gate_yard
    When harbormouse plays "move <to>"
    Then the player is refused with "<code>"
    And harbormouse stands at <from> in gate_yard, facing s

    Examples:
      | why                          | from | to   | code          |
      | leaves the grid              | 2,0  | 2,-1 | OUT_OF_BOUNDS |
      | meets a blocking tile        | 2,0  | 1,1  | BLOCKED       |
      | cuts between blocked corners | 2,1  | 1,2  | BLOCKED       |
      | meets an actor               | 2,0  | 3,0  | OCCUPIED      |
      | climbs past max_climb        | 2,1  | 3,1  | TOO_STEEP     |
      | goes further than one tile   | 2,0  | 4,0  | NOT_ADJACENT  |
      | goes nowhere                 | 2,0  | 2,0  | NOT_ADJACENT  |

  Scenario: No exit, no travel
    Given docks_street has no exit to mira_rooms
    When rowan goes to mira_rooms from docks_street
    Then the intent is refused with NO_EXIT and rowan stays in docks_street

  Scenario Outline: A locked exit is refused NO_EXIT with its text from either end and changes nothing
    Given rowan stands in <area>, the stairs exit needs brass_key, rowan has none, and travel moves <when>
    When rowan goes via stairs
    Then the player is refused with "NO_EXIT: The stair door is locked."
    And rowan changed no state

    Examples:
      | area       | when                               |
      | docks_shop | at once                            |
      | docks_shop | inside a nested attempt            |
      | docks_shop | after a teleport the attempt skips |
      | mira_rooms | at once                            |

  Scenario: Hidden exit
    Given the trapdoor is hidden and rowan does not carry found_trapdoor
    Then rowan's view does not list the trapdoor
    When rowan goes via the trapdoor
    Then the intent is refused with NO_EXIT and rowan stays in docks_shop

  Scenario: After a round, travel, rules and the GM's summary leave out an exit the pack drops and what it adds
    Given a docks session
    And checkpoints are taken every 1 rounds
    And one round has committed
    When the pack drops the stairs, and adds a cellar below the shop, its keeper and a story that rings at the street
    And the pack adds a chute to the cellar that opens for anyone in the street, and shop verbs that slip into the cellar and leave a note in it
    And the operator runs migrate
    Then the command exits 0
    And none of what the pack added exists
    And rowan's only exit is docks_street
    And Rowan's "slip" is refused NO_EXIT
    And Rowan's "scrawl" is refused UNKNOWN_ID
    And rowan is still in docks_shop and no note was left
    When rowan tries the new exit and then goes to the street
    Then the try is refused with NO_EXIT, rowan is in docks_street and the story has not rung
    And the GM's login lists the loft and Mira, and not the cellar, its keeper or the keeper's habit

  Scenario: With no GM, a lone traveller arrives on the travel line
    Given a travel costs 10 ticks and rowan holds brass_key
    When rowan goes via stairs
    Then the world is at tick 1300 and rowan is in mira_rooms
    And rowan's line shows "mira_rooms"

  Scenario: Arrival is stamped at its exact tick and the actor acts next round
    Given rounds are 5 ticks while a PC is claimed and a travel costs 2 ticks
    When rowan goes via stairs
    Then the round still ends at tick 1295
    And Rowan is in mira_rooms
    And a verb from rowan is accepted from the round starting at tick 1295

  Scenario: Fast-forward when all claimed PCs are busy plays through both arrivals
    Given rowan and nell are claimed and both busy, with no GM
    Then the session plays rounds to tick 1295 then tick 1300 without waiting on the wall clock
    And Bram has flag tolled

  Scenario: GM mode waits for commit
    Given a GM is in the session and both PCs are busy
    Then nothing advances until the GM commits

  Scenario: Fast-forward is capped
    Given busy_until is 200 rounds away and max_fastforward_rounds is 12
    Then 12 rounds run and the rest continues on the next action
    And spook verify passes

  Scenario: A player map lists the areas rowan visited, across sittings, and takes no round
    Given rowan visited the shop and mira_rooms in an earlier session
    When play joins the session again
    Then play's map lists the shop and mira_rooms and not the trapdoor
    And round index is 0

  Scenario: After a move, the view carries the areas past its exits that the map knows
    Given rowan visited the shop and mira_rooms in an earlier session
    When rowan is claimed and goes to Docks Street
    Then the Docks Street view carries the shop nearby, with its stairs, and not Gate Yard
