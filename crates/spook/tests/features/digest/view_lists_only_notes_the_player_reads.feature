Feature: The view lists only notes the player reads

  Scenario: A note left to someone else in another place is not in the player's view
    Given the docks pack where Mira's door note is left to Wren in Mira's rooms
    When thirteen rounds pass
    Then the player view for "rowan" does not list "note_mira_door"
