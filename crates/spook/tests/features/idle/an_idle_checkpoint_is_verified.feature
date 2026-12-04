Feature: An idle checkpoint is verified

  Scenario: The host verifies the checkpoint that idle rounds commit while it runs
    When a session with no claims and a checkpoint every round wakes past its interval
    Then the host verifies up to the last idle round
