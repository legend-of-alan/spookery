Feature: Claims say who is present

  Scenario: The players condition counts claimed PCs
    Given a pack with a habit rule that requires players == 0
    When "rowan" claims and a round commits
    Then the habit does not fire
    When "rowan" leaves and a round commits
    Then the habit fires

  Scenario: Say routing reaches only claimed PCs
    Given a docks session with "rowan" claimed and "wren" not claimed
    When the GM says a line to the session
    Then "rowan" hears it and "wren" does not

  Scenario: The GM status reply lists the claimed PCs
    Given a docks session with "rowan" and "wren" claimed
    When "wren" leaves
    Then status shows players 1 and actors_present "rowan"

  Scenario: A round after a player leaves passes verify
    Given a docks session with "rowan" and "wren" claimed
    When "wren" leaves
    And a round commits
    Then spook verify passes
