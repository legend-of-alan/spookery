Feature: One action lifecycle

  Every verb starts and ends through one path. One that takes no ticks ends
  in the round it starts.

  Background:
    Given a docks session with Rowan and Wren present in the shop

  Scenario: An instant action lands this round and uses the act
    When Rowan plays "take lamp_oil"
    Then Rowan holds 1 lamp_oil
    And Rowan has used the act of round 1

  Scenario: A travel whose rule takes ticks keeps the actor in its area until it ends
    Given Rowan holds the brass key
    And a travel takes 10 ticks
    When Rowan plays "travel stairs"
    Then Rowan is at docks_shop
    And Wren's look shows Rowan
    And Rowan's look shows "traveling until tick 1090"
    And spook verify passes on this pack
    When rounds pass until tick 1090
    Then Rowan is at mira_rooms

  Scenario Outline: A timed travel is refused when the actor is moved to <destination> before it ends
    Given Rowan holds the brass key
    And a travel takes 10 ticks
    And the rule "shove" moves the actor it names to <destination>
    When Rowan plays "travel stairs"
    And Wren plays "shove rowan"
    And rounds pass until tick 1090
    Then the round refused Rowan's action with NOT_AT_EXIT
    And Rowan is at <area>

    Examples:
      | destination             | area         |
      | 1,1 of their area       | docks_shop   |
      | the street's own stairs | docks_street |

  Scenario: A travel by an unnamed exit lands in the round it starts and reads the name of the area it goes to
    When Rowan plays "travel docks_street"
    Then Rowan is at docks_street
    And Rowan's look and every area change Rowan saw last round name "Docks Street"
    When Rowan plays "travel docks_shop"
    Then Rowan is at docks_shop
    And Rowan's look and every area change Rowan saw last round name "Docks Shop"

  Scenario: A timed teleport lands like travel
    Given the rule "blink" teleports Rowan to mira_rooms and takes 10 ticks
    When Rowan plays "blink"
    Then Rowan is at docks_shop
    And Rowan's look shows "blinking until tick 1090"
    When rounds pass until tick 1090
    Then Rowan is at mira_rooms

  Scenario: A cooldown keeps the actor busy after the end
    Given the rule "chant" takes 5 ticks and has a cooldown of 3 ticks
    When Rowan plays "chant"
    And rounds pass until tick 1085
    Then Rowan's look shows "recovering until tick 1088"
    And Rowan's "wait" is refused BUSY at once
    When rounds pass until tick 1090
    Then Rowan's "wait" lands

  Scenario: Migrate ends an action whose rule the pack dropped
    Given the rule "chant" takes 20 ticks
    When Rowan plays "chant"
    And the pack drops the rule "chant"
    And the operator runs migrate
    Then the command exits 0
    And Rowan's "wait" lands
    And spook verify passes

  Scenario: A free instant drink does not use the act
    Given the rule "drink" does not count its start as an act
    When Rowan plays "drink"
    Then "drink" ended
    And Rowan has used no act

  Scenario: A free instant drink and a take both land in one round
    Given the rule "drink" does not count its start as an act
    When Rowan plays "drink" and "take lamp_oil" in the same round
    Then "drink" ended
    And Rowan holds 1 lamp_oil
    And Rowan has used the act of round 1
