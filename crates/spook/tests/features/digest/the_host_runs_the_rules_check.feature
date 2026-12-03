Feature: The host runs the rules check

  Scenario: A failed rules check is reported at a checkpoint and when spook run opens the pack, and play goes on
    Given a docks table with checkpoint_every set to 2 and "rowan" seated
    And "rowan" has waited once
    When round 1's intents are taken out of its line
    And "rowan" has waited once
    Then the host says the rules check failed at round 1
    And "rowan" has waited once
    When spook run stops and starts again
    Then the host says the rules check failed at round 1

  Scenario: Stopping spook run commits the rounds its journal line had not yet written
    Given a docks table with commit_every set to 3 and "rowan" seated
    When "rowan" waits 4 times, each round printed
    And the operator stops spook run
    Then round index is 4
