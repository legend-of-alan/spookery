Feature: A round returns its output

  Scenario: The GM's round lists its rolls, its dice and what it changed
    Given a docks session with a GM and a travelling wren claimed
    When the GM queues "exert" for "rowan"
    And the GM queues "hit" for "rowan"
    And the GM queues a 10-tick travel for "rowan"
    And the next heartbeat runs a round
    Then the GM's round lists one roll
    And the GM's round lists the dice line
    And the GM's round changes "actor_last_act_round rowan"

  Scenario: A line shown to two players appears once in the GM's round
    Given a docks session with a stub GM, Harbormouse and Rowan claimed in the yard where a hail shows to everyone
    When Harbormouse queues "hail"
    And the next heartbeat runs a round
    Then the GM's round shows "A hail rings across the yard." once to "harbormouse, rowan"

  Scenario: The GM's round lists the verbs a player and the GM queued that the round refused, and no habit
    Given a docks session with a GM where 12 verbs are queued, and harbormouse is claimed
    When Harbormouse queues "wait"
    And the GM queues "strike" at "harbormouse" for "briar"
    And the next heartbeat runs a round
    Then the GM's round refuses "harbormouse wait BUDGET, briar strike BUDGET"
