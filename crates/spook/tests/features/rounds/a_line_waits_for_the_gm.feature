Feature: A line waits for the GM

  Scenario: With no GM a wait commits one round
    Given a docks table with a seated player
    When the player waits
    Then world_time is 1085
    And round index is 1
    And one round was played

  Scenario: An empty commit writes no round file
    Given a docks table with a seated GM
    When the GM commits the round
    Then no round was played
    And world_time is 1080

  Scenario: spook round plays one round
    Given a docks table
    When the operator runs spook round
    Then the command exits 0
    And round index is 1
    And one round was played

  Scenario: A verb waits for the GM and lands when the GM commits
    Given a docks table with a GM and a seated player
    When the player travels to "docks_street"
    Then the player line is queued
    And no round was played
    When the GM commits the round
    Then one round was played
    And rowan is in docks_street
