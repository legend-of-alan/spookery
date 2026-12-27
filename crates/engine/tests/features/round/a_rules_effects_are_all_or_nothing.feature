Feature: A rule's effects are all or nothing

  Scenario: A rule whose second effect is refused leaves the first effect unapplied and its cost unpaid
    Given a docks rule overreach that costs 1 rest, adds 1 lamp oil and then removes 8
    When Rowan plays overreach
    Then the shop holds 4 lamp oil
    And Rowan's rest is 3
    And Rowan's verb is refused OUT_OF_RANGE

  Scenario Outline: With nell a cast member the save does not list, a rule that <effect> is refused UNKNOWN_ID
    Given the docks pack has a cast member nell the save does not list and a rule "<verb>" that <effect>
    When Rowan plays <verb>
    Then Rowan's verb is refused UNKNOWN_ID

    Examples:
      | verb | effect              |
      | mark | marks her           |
      | peek | reads her vigor     |
      | tell | leaves her a memory |

  Scenario: A refused change rule sets neither of its flags
    Given a street rule that sets 2 flags and then takes 1 lamp oil when Rowan arrives
    When Rowan travels to the street
    Then neither flag is set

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
