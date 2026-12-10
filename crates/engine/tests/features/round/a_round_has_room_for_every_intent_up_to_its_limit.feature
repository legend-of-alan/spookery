Feature: A round has room for every intent up to its limit

  Scenario: An intent past the round's intent limit is refused BUDGET
    Given a docks session
    When the GM queues 12 waits for Harbormouse and Rowan and then Wren's wait, and the round plays
    Then Wren's wait is refused BUDGET and nothing is left queued

  Scenario: A rule with five effects lands every effect
    Given a docks rule "stock_up" that adds 1 lamp oil to the shop five times
    When Rowan plays stock_up
    Then the shop holds 9 lamp oil
    And Rowan's verb is not refused

  Scenario: A busy round lands for every player
    Given docks rules "rearrange", "tidy" and "sweep" that each set 10 flags on the world
    When Rowan plays rearrange, Wren plays tidy and Harbormouse plays sweep in the same round
    Then all 30 flags are set and no verb is refused

  Scenario: A busy round refuses neither player's memory writes
    Given a docks rule "recall" that writes 5 memories
    When Rowan recalls and then Wren recalls in the same round
    Then neither recall is refused
