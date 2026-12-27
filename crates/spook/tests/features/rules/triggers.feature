Feature: Triggers

  Scenario: Arrival hangs on the area
    When nell travels via door into docks_shop
    Then nell has flag heard_bell
    When wren teleports into docks_shop by an author rule
    Then wren has flag heard_bell

  Scenario Outline: A travel fires the leave rule, and an arrival rule that reads the tile the actor lands on
    Given the shop's exit to the street leads to <to_tile> with to_rotation unset
    And a story flags who leaves the shop, and tells an arrival on 0,3 of the street from one on its other tiles
    And rowan stands at 2,0 in docks_shop
    When Rowan types "travel docks_street"
    Then rowan's flags are "<flags>"

    Examples:
      | to_tile | flags             |
      | 0,3     | departed, ferried |
      | 1,3     | cobbled, departed |

  Scenario: A step inside an area is no arrival and no leaving
    Given a story flags who leaves the shop, and tells an arrival on 0,3 of the street from one on its other tiles
    And rowan stands at 1,3 in docks_street
    When Rowan types "move 0,3"
    Then rowan stands at 0,3 in docks_street, facing w
    And rowan's flags are "none"

  Scenario: Downed at 0 hp
    Given briar has 3 hp and a story rule on hp crosses <=0 sets flag downed
    When an attack removes 4 hp
    Then briar has flag downed

  Scenario: A change rule does not fire while its watch stays true
    Given briar has 1 hp and a story rule on hp crosses <=1 sets flag downed
    When another round passes
    Then briar does not have flag downed

  Scenario: An arrival with a flag sets a flag and turns the world's tide
    Given nell has flag found_key and arrives at mira_rooms
    Then nell has flag found_ledger and the world's tide is 1

  Scenario: Two rules that set each other's flags stop at depth 4
    Given two rules that set each other's watched flag
    Then spook check warns of a cycle, and a round stops at depth 4 and still commits

  Scenario: spook check accepts a rule that shows an arrival only to its subject
    Given a rule on an arrival shows text to the subject
    When the operator runs spook check
    Then the command exits 0
    And stdout says "no problems"

  Scenario: Entering the bog rolls stamina
    When nell enters the bog
    Then that arrival rolled stamina and spook verify reproduces it
