Feature: A round refusal names the gap

  Scenario: A verb refused during the round names the vigor it lacks
    Given a docks session where push and shove each cost 1 vigor
    When the GM is in the session and play joins
    And play queues "push"
    And play queues "shove"
    And the next heartbeat runs a round
    Then play's error shows "You cannot afford vigor. [CANT_AFFORD]" once
    And play does not show the intent ids the GM saw queued

  Scenario: A locked exit refused during the round keeps its sentence
    Given a docks session where the loft opens only to whoever holds the tonic
    When the GM is in the session and play joins
    And play queues "drop tonic"
    And play queues "travel loft"
    And the next heartbeat runs a round
    Then play's error shows "The loft door is locked. [NO_EXIT]" once

  Scenario: A missing item refused during the round sends no missing field
    Given a docks session with a GM and Harbormouse claimed
    When Harbormouse queues "drop tonic"
    And Harbormouse queues "use tonic"
    And the next heartbeat runs a round
    Then Harbormouse's refused message for "MISSING_ITEM" has no missing field

  Scenario: A strike on someone who is out of sight when the round applies is refused
    Given a docks session with a GM, Harbormouse claimed and a strike success_at of "1d20 + 18"
    When Harbormouse queues "travel wheel_shed"
    And Harbormouse queues "strike briar"
    And the next heartbeat runs a round
    Then Harbormouse's refused message for "NOT_IN_SPEC" has no missing field
    And the GM sees no roll

  Scenario: A strike the GM sends across areas is refused at once
    Given a docks session with a GM
    When the GM sends Harbormouse's strike on bram
    Then the GM's queue is refused "NOT_IN_SPEC"

  Scenario Outline: The GM's queue that holds a PC, names no actor or has bad arguments is refused at once
    Given a docks session with a GM and a claimed PC
    When the GM's queue has the arguments <args>
    Then the GM's queue is refused "<code>"

    Examples:
      | args                                                      | code           |
      | {"actor":"rowan","hold_ticks":1}                          | ACTOR_MISMATCH |
      | {"actor":"wren","hold_ticks":1}                           | ACTOR_MISMATCH |
      | {"actor":"nobody","hold_ticks":1}                         | UNKNOWN_ID     |
      | {"hold_ticks":1}                                          | SCHEMA         |
      | {"actor":"","hold_ticks":1}                               | SCHEMA         |
      | {"actor":"actor:mira","hold_ticks":1}                     | SCHEMA         |
      | {"actor":"mira"}                                          | SCHEMA         |
      | {"actor":"mira","hold_ticks":601}                         | SCHEMA         |
      | {"actor":"mira","hold_ticks":-1}                          | SCHEMA         |
      | {"actor":"mira","hold_ticks":1.5}                         | SCHEMA         |
      | {"actor":"mira","hold_ticks":1,"target":"docks_street"}   | SCHEMA         |
      | {"actor":"mira","hold_ticks":1,"ticks":1}                 | SCHEMA         |

  Scenario: An NPC habit refused for cost sends no player message
    Given Bram can pay for a habit until Harbormouse spends Bram's vigor
    When Harbormouse saps Bram
    Then the player sees no refused message
    And Bram does not have flag heaved
