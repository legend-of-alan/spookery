Feature: Verify names a malformed journal record

  Scenario: A field with the wrong type is named
    Given a docks session
    When the operator tries a round
    And the round record's presence_players is a string
    And the operator runs verify
    Then the command exits 1
    And stderr names the round record and the field presence_players

  Scenario: An unknown key is refused
    Given a docks session
    When the operator tries a round
    And the round record gains an unknown key
    And the operator runs verify
    Then the command exits 1
    And stderr names that unknown key
