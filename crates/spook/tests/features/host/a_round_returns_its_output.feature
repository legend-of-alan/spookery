Feature: A round returns its output

  Scenario: A GM commit that fast-forwards still reports the committed round's rolls
    Given a docks session with a GM and a travelling wren claimed
    When the GM queues "exert" for "rowan"
    And the GM queues "hit" for "rowan"
    And the GM queues a 10-tick travel for "rowan"
    And the GM commits the round
    Then the commit reply lists one roll
    And the commit reply lists the committed round's dice line

  Scenario: A busy refusal with no GM refreshes every player
    Given a docks session with rowan and wren claimed and no GM
    And both players are travelling
    When "rowan" sends a verb
    Then "rowan" gets a refused line with code BUSY
    And each player then gets one view after the refusal
    And the host prints its status once

  Scenario: A line shown to two players appears once in the commit reply
    Given a docks session with a stub GM, Harbormouse and Rowan claimed in the yard where a hail shows to everyone
    When Harbormouse queues "hail"
    And the GM commits the round
    Then the commit reply shows "A hail rings across the yard." once to "harbormouse, rowan"

  Scenario: The status names who the round waits for, and the GM's own commit does not wait for them
    Given a docks session with a stub GM, Harbormouse and Rowan claimed in the yard where a hail shows to everyone
    Then the status waits on "harbormouse, rowan"
    When Harbormouse queues "wait"
    Then the status waits on "rowan"
    When the GM commits the round
    Then the commit reply changes "actor_last_act_round harbormouse"

  Scenario: The status waits on no one while every claimed PC is busy
    Given a GM is in the session and both PCs are busy
    Then the status waits on ""

  Scenario: The commit reply lists the verbs a player and the GM queued that the round refused, and no habit
    Given a docks session where the GM is in the session and has queued 12 waits for Rowan and Wren, and harbormouse is claimed
    When Harbormouse queues "wait"
    And the GM queues "strike" at "harbormouse" for "briar"
    And the GM commits the round
    Then the commit reply refuses "harbormouse wait BUDGET, briar strike BUDGET"

  Scenario: The commit reply covers every round of a fast-forward
    Given a docks session with a GM and wren claimed on a two-round walk while Briar whistles to her
    When the GM commits the round
    Then the commit reply changes "actor_position wren"
    And the commit reply changes "actor_last_act_round briar"
    And the commit reply names a journal file
    And the commit reply shows "Briar whistles." to "wren" once for each round it played
