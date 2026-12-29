Feature: A queued wait survives the claim

  Scenario: No idle round is due just after a player's round
    When a player leaves just after their wait ran, and an interval passes

  Scenario: The first idle round runs a wait its player left queued, once
    When a player queues a wait and leaves before the heartbeat, and an interval passes
