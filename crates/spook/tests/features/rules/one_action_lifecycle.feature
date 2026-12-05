Feature: One action lifecycle

  Every verb starts and ends through one path. One that takes no ticks ends
  in the round it starts. A walk that takes ticks puts the walker on the exit until they arrive.

  Background:
    Given a docks session with Rowan and Wren present in the shop

  Scenario: An instant action lands this round and uses the act
    When Rowan plays "take lamp_oil"
    Then Rowan holds 1 lamp_oil
    And Rowan has used the act of round 1

  Scenario: A walker is on the stairs and in neither place
    Given the stairs take 10 ticks and Rowan holds the brass key
    When Rowan plays "travel stairs"
    Then Rowan is at path:stairs
    And Wren's look does not show Rowan
    And Rowan's look shows "on the stairs until tick 1090"
    And spook verify passes on this pack
    When rounds pass until tick 1090
    Then Rowan is at mira_rooms

  Scenario Outline: A walker on an unnamed two-way path reads the name of the end they head for, whether the walk ends in the round it starts or later
    Given the two-way path between the shop and the street takes <ticks> ticks
    When Rowan plays "travel docks_street"
    Then Rowan is at <where out>
    And Rowan's look shows "<busy line out>"
    And Rowan's look and every place change Rowan saw last round name "Docks Street"
    When rounds pass until tick <turn back tick>
    And Rowan plays "travel docks_shop"
    Then Rowan is at <where back>
    And Rowan's look shows "<busy line back>"
    And Rowan's look and every place change Rowan saw last round name "Docks Shop"

    Examples:
      | ticks | where out                    | busy line out                       | turn back tick | where back                   | busy line back                    |
      | 10    | path:docks_shop.docks_street | on the Docks Street until tick 1090 | 1090           | path:docks_shop.docks_street | on the Docks Shop until tick 1100 |
      | 2     | docks_street                 |                                     | 1085           | docks_shop                   |                                   |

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
