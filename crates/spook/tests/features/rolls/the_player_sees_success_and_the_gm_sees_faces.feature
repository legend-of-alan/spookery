Feature: The player sees success and the GM sees faces

  Scenario: A live exert returns success without faces
    Given a docks session with a claimed PC
    When the player rolls exert
    Then the player sees a roll success
    And world_time reaches 1081
