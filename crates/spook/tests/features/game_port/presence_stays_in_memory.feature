Feature: Presence stays in memory

  Scenario: A claim writes nothing under state
    Given a docks session
    When the host serves the pack
    And the state directory is remembered
    And a player claims a PC
    Then the state directory is unchanged
    And state_rev is 0

  Scenario: A player leaving writes nothing under state
    Given a docks session with a claimed PC
    When the state directory is remembered
    And the player leaves
    Then the state directory is unchanged
    And state_rev is 0

  Scenario: A host restart starts with nobody present
    Given a docks session with a claimed PC
    When the host restarts
    Then nobody is present
