Feature: Verify names a malformed journal line

  Scenario: A field with the wrong type is named
    Given a docks session
    When the operator tries a round
    And round 1's change line has a string presence_players
    And the operator runs verify
    Then the command exits 1
    And stderr names the change line and the field presence_players

  Scenario: An unknown key is refused
    Given a docks session
    When the operator tries a round
    And round 1's change line gains an unknown key
    And the operator runs verify
    Then the command exits 1
    And stderr names that unknown key
