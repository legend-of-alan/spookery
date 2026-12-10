Feature: A commit never moves last_round_at back

  Scenario Outline: A commit stamps the later of the host clock and last_round_at, so the next wake plays no extra rounds
    Given a bare pack whose last round was at "2026-01-01T00:00:00Z"
    When a player verb commits at "<clock>"
    Then last_round_at is "<stamp>"
    When the session wakes at "2026-01-01T00:00:30Z"
    Then the save is at round 1 and state_rev 1, with world_time 5

    Examples:
      | clock                | stamp                |
      | 2025-12-31T00:00:00Z | 2026-01-01T00:00:00Z |
      | 2026-01-01T00:00:20Z | 2026-01-01T00:00:20Z |
