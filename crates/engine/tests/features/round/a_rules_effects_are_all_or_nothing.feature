Feature: A rule's effects are all or nothing

  Scenario: A rule whose second effect is refused leaves the first effect unapplied and its cost unpaid
    Given a docks rule overreach that costs 1 rest, adds 1 lamp oil and then removes 8
    When Rowan plays overreach
    Then the shop holds 4 lamp oil
    And Rowan's rest is 3
    And Rowan's verb is refused OUT_OF_RANGE

  Scenario: An effect on a cast member the save does not list is refused UNKNOWN_ID
    Given the docks pack has a cast member nell the save does not list and a rule "mark" that marks her
    When Rowan plays mark
    Then Rowan's verb is refused UNKNOWN_ID

  Scenario: A meter read on a cast member the save does not list is refused UNKNOWN_ID
    Given the docks pack has a cast member nell the save does not list and a rule "peek" that reads her vigor
    When Rowan plays peek
    Then Rowan's verb is refused UNKNOWN_ID

  Scenario: A rule over the effect cap is refused, not truncated
    Given max_effects_per_intent is 1 and a rule with 2 effects
    Then no effect from that rule applies

  Scenario Outline: A refused change rule sets neither of its flags
    Given <a refused change rule>
    When Rowan walks to the street
    Then neither flag is set

    Examples:
      | a refused change rule                                                              |
      | max_effects_per_intent is 1 and a street rule that sets 2 flags when Rowan arrives |
      | a street rule that sets 2 flags and then takes 1 lamp oil when Rowan arrives       |

  Scenario: A refused roll is not reported as a success
    Given a docks rule spilled that rolls exert and then removes 8 lamp oil
    When Rowan plays spilled
    Then the shop holds 4 lamp oil
    And no roll is reported
    And Rowan's verb is refused OUT_OF_RANGE

  Scenario: A later intent sees what the earlier one already did
    Given the docks pack, where Mira's door-note habit is due
    When the GM queues mira wait and an empty round plays
    Then the wait lands, and Mira's habit does not run because she already acted this round
