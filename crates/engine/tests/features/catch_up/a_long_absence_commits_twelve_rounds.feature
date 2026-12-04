Feature: A long absence commits twelve rounds

  Scenario: Seventy-two hours of catch-up commits twelve 60-tick rounds and leaves last_round_at and the pack files alone
    When seventy-two hours of catch-up run
    Then the save is at round 12 and state_rev 12, with world_time 720
    And last_round_at is still "2026-01-01T00:00:00Z"
    And no file outside state/ changed

  Scenario: One hour of catch-up commits eight 60-tick rounds and leaves last_round_at and the pack files alone
    When one hour of catch-up runs
    Then the save is at round 8 and state_rev 8, with world_time 480
    And last_round_at is still "2026-01-01T00:00:00Z"
    And no file outside state/ changed
