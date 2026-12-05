Feature: A commit shows the GM its rolls, dice and changes

  Scenario: The GM view shows a commit's rolls, dice and changes
    Given a docks session with a GM and "wren" claimed
    When the GM queues "exert" for "rowan" and commits
    Then the GM terminal shows one roll line and one dice line for "Rowan"
    And the GM shows "Changed:"
    And the GM shows "Roll: 8 vs 0, success"
    And the GM shows "dice 2d6 → 5, 2 = 7 + 1"
    When the GM types "commit"
    Then the GM shows "Nothing changed."
