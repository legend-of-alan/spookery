Feature: The host reports a failed rules check

  Scenario: A failed rules check at a checkpoint is reported, and play goes on
    Given a docks table with checkpoints every 2 rounds and "rowan" seated
    And "rowan" has waited once
    When round 1's intents are taken out of its line
    And "rowan" has waited once
    Then the host says the rules check failed at round 1
    And "rowan" has waited once
