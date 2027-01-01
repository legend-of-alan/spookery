Feature: A round has room for every intent up to its limit

  Scenario Outline: A round's 12 intent slots go to players' verbs first, then the GM's, then habits, and a verb past them is refused BUDGET
    Given the docks pack, where Mira's door-note habit is due
    When the GM queues <count> waits for <actor>, Rowan queues a wait, and the round plays with <players>
    Then the refusals are "<refusals>" and nothing is left queued
    And Mira <left> her door note

    Examples:
      | count | actor  | players        | refusals      | left          |
      | 10    | Aldric | Rowan present  |               | left          |
      | 10    | Aldric | nobody present |               | left          |
      | 12    | Aldric | Rowan present  | aldric BUDGET | did not leave |
      | 12    | Wren   | Rowan present  | wren BUDGET   | did not leave |
      | 12    | Wren   | nobody present | wren BUDGET   | did not leave |
