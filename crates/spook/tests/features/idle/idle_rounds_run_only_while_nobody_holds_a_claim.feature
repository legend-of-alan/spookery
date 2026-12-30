Feature: Idle rounds run only while nobody holds a claim

  Scenario: No idle round is due just after a player's round
    When a player leaves just after their wait ran, and an interval passes

  Scenario Outline: The next heartbeat runs a wait its player left queued, with idle <idle>
    When idle is <idle>, a player queues a wait and leaves, and a heartbeat passes

    Examples:
      | idle |
      | on   |
      | off  |

  Scenario: No idle round runs while the GM holds its claim with no player there
    When an interval passes with only the GM in the session
    Then no round has run
    When the GM leaves and an interval passes
    Then 12 idle rounds have played and written 60 ticks each
