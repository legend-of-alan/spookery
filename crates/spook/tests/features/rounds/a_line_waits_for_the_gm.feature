Feature: A line waits for the GM

  Scenario: With no GM a wait commits one round
    Given a docks session with a claimed PC
    When the player waits
    Then world_time reaches 1085
    And round index is 1

  Scenario: An empty commit writes no round file
    Given a docks session with a GM
    When the GM commits the round
    Then round index is 0
    And world_time is 1080

  Scenario: spook round plays one round
    Given a docks session
    When the operator runs spook round
    Then the command exits 0
    And round index is 1

  Scenario: A verb waits for the GM and lands when the GM commits
    Given a docks session with a GM and a claimed PC
    When the player travels to "docks_street"
    Then the player line is queued
    And round index is 0
    When the GM commits the round
    Then round index is 1
    And rowan is in docks_street
