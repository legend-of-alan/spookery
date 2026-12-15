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

  Scenario: The commit reply lists each line a round showed, with who got it
    Given a docks session with a stub GM and Harbormouse claimed
    When Harbormouse queues "ask briar"
    And the GM commits the round
    Then the commit reply shows "Briar steps aside." once to "harbormouse"

  Scenario: A line shown to two players appears once in the commit reply
    Given a docks session with a stub GM, Harbormouse and Rowan claimed in the yard where a hail shows to everyone
    When Harbormouse queues "hail"
    And the GM commits the round
    Then the commit reply shows "A hail rings across the yard." once to "harbormouse, rowan"
    And "harbormouse" and "rowan" each got "A hail rings across the yard." once

  Scenario: The commit reply lists a verb the round refused
    Given a docks session with a stub GM, Harbormouse claimed and a strike success_at of "1d20 + 18"
    When Harbormouse queues "travel wheel_shed"
    And Harbormouse queues "strike briar"
    And the GM commits the round
    Then the commit reply refuses "harbormouse strike NOT_IN_SPEC"

  Scenario: The commit reply lists a refused verb the GM queued for an NPC
    Given a docks session with a stub GM and Harbormouse claimed
    When Harbormouse queues "travel wheel_shed"
    And the GM queues "strike" at "harbormouse" for "briar"
    And the GM commits the round
    Then the commit reply refuses "briar strike NOT_IN_SPEC"

  Scenario: The commit reply lists the verb refused past the round's intent limit
    Given a docks session where the GM is in the session and has queued 12 waits for Rowan and Wren, and harbormouse is claimed
    When Harbormouse queues "wait"
    And the GM commits the round
    Then the commit reply refuses "harbormouse wait BUDGET"

  Scenario: The commit reply covers every round of a fast-forward
    Given a docks session with a GM and wren claimed on a two-round walk while Briar whistles to her
    When the GM commits the round
    Then the commit reply changes "actor_position wren"
    And the commit reply shows "Briar whistles." to "wren" once for each round it played
