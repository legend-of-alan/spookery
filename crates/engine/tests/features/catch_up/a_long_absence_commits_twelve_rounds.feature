Feature: A long absence commits twelve rounds

  Scenario: Seventy-two hours after the last round, a wake commits twelve rounds stamped with that time
    Given a bare pack whose last round was at "2026-01-01T00:00:00Z"
    When the session wakes at "2026-01-04T00:00:00Z"
    Then the save is at round 12 and state_rev 12, with world_time 720
    And last_round_at is "2026-01-04T00:00:00Z"
    And no file outside state/ changed

  Scenario: One hour after the last round, a wake commits eight rounds stamped with that time
    Given a bare pack whose last round was at "2026-01-01T00:00:00Z"
    When the session wakes at "2026-01-01T01:00:00Z"
    Then the save is at round 8 and state_rev 8, with world_time 480
    And last_round_at is "2026-01-01T01:00:00Z"
    And no file outside state/ changed

  Scenario: A wake refuses a last_round_at written in another form
    Given a bare pack whose last round was at "2026-01-01t00:00:00z"
    When the session wakes at "2026-01-04T00:00:00Z"
    Then the wake is refused SCHEMA
    And no file outside state/ changed
