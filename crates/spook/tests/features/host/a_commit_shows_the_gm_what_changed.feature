Feature: A commit shows the GM its rolls, dice, changes, shown lines and refusals

  Scenario: The GM view shows a commit's rolls, dice and changes
    Given a docks session with a GM and "wren" claimed
    When the GM queues "exert" for "rowan" and commits
    Then the GM terminal shows one roll line and one dice line for "Rowan"
    And the GM shows "Changed:"
    And the GM shows "Roll: 8 vs 0, success"
    And the GM shows "dice 2d6 → 5, 2 = 7 + 1"
    When the GM types "commit"
    Then the GM shows "Nothing changed."

  Scenario: The GM terminal shows what a commit showed and refused
    Given a docks session with a GM and "harbormouse" claimed
    When Harbormouse queues "ask briar"
    And the GM types "commit"
    Then the GM shows "Shown to Harbormouse: Briar steps aside."
    When Harbormouse queues "travel wheel_shed"
    And Harbormouse queues "strike briar"
    And the GM types "commit"
    Then the GM shows "Refused: Harbormouse strike, NOT_IN_SPEC"

  Scenario: The GM terminal shows what a walk changed
    Given a docks session with a GM and wren claimed on a two-round walk
    When the GM types "commit"
    Then the GM shows "actor_position wren"
    And the GM does not show "Nothing changed."
