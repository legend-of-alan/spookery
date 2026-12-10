Feature: A round refusal names the gap

  Scenario: A verb refused during the round names the vigor it lacks
    Given a docks session where push and shove each cost 1 vigor
    When the GM is in the session and play joins
    And play queues "push"
    And play queues "shove"
    And the GM commits the round
    Then play's error shows "You cannot afford vigor. [CANT_AFFORD]" once
    And play does not show the intent ids the GM saw queued

  Scenario: A locked exit refused during the round keeps its sentence
    Given a docks session where dropping the tonic locks the loft
    When the GM is in the session and play joins
    And play queues "drop tonic"
    And play queues "travel loft"
    And the GM commits the round
    Then play's error shows "The loft door is locked. [NO_EXIT]" once

  Scenario: A missing item refused during the round sends no missing field
    Given a docks session with a stub GM and Harbormouse claimed
    When Harbormouse queues "drop tonic"
    And Harbormouse queues "use tonic"
    And the GM commits the round
    Then Harbormouse's refused message for "MISSING_ITEM" has no missing field

  Scenario: A strike on someone who is out of sight when the round applies is refused
    Given a docks session with a stub GM, Harbormouse claimed and a strike success_at of "1d20 + 18"
    When Harbormouse queues "travel wheel_shed"
    And Harbormouse queues "strike briar"
    And the GM commits the round
    Then Harbormouse's refused message for "NOT_IN_SPEC" has no missing field
    And the GM sees no roll

  Scenario: A strike the GM sends across places is refused at once
    Given a docks session with a GM
    When the GM sends Harbormouse's strike on bram
    Then the GM's queue is refused "NOT_IN_SPEC"

  Scenario: A refusal past the round's intent limit sends no missing field
    Given a docks session where the GM is in the session and has queued 12 waits for Rowan and Wren, and harbormouse is claimed
    When Harbormouse queues "wait"
    And the GM commits the round
    Then Harbormouse's refused message for "BUDGET" has no missing field

  Scenario: An NPC habit refused for cost sends no player message
    Given Bram can pay for a habit until Harbormouse spends Bram's vigor
    When Harbormouse saps Bram
    Then the player sees no refused message
    And Bram does not have flag heaved
