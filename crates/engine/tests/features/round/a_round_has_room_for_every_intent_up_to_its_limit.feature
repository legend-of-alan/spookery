Feature: A round has room for every intent up to its limit

  Scenario: An intent past the round's intent limit is refused BUDGET
    Given a docks session
    When the GM queues 12 waits for Harbormouse and Rowan and then Wren's wait, and the round plays
    Then Wren's wait is refused BUDGET and nothing is left queued
