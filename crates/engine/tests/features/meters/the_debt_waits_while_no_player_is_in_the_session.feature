Feature: The debt waits while no player is in the session

  Scenario: Through twelve committed empty rounds, the debt rule waits while no player is in the session
    Given rowan's "assassination_debt" meter is 2
    And Mira's first habit advances it, with "if: players >= 1"
    When twelve empty rounds pass
    Then round 12 is committed
    And assassination_debt is still 2
