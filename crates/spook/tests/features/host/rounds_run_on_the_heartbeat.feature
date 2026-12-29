Feature: Rounds run on the heartbeat

  Scenario: A player's verb runs on the next heartbeat with a GM in the session, and the player gets its round and view
    Given a docks session with a GM and a claimed PC
    When the player queues "travel docks_street"
    Then the player line is queued
    And round index is 0
    When the next heartbeat runs a round
    Then round index is 1
    And rowan is in docks_street
    And the player gets the round at tick 1081, then a view of docks_street

  Scenario: An NPC's verb the GM queued runs on the next heartbeat
    Given a docks session with a GM and a claimed PC
    When the GM queues "wait" for "aldric"
    And the next heartbeat runs a round
    Then the GM's round changes "actor_last_act_round aldric"

  Scenario: An NPC's verb the GM queued runs with no player present
    Given a docks session with a GM
    When the GM queues "wait" for "aldric"
    And the next heartbeat runs a round
    Then the GM's round changes "actor_last_act_round aldric"

  Scenario: Heartbeats that change nothing write no file and send no message, and the save verifies after a later round
    Given a docks session with a GM and a claimed PC where no habit acts
    When the player waits
    And the state directory is remembered
    And 50 heartbeats pass with no verb queued
    Then the state directory is unchanged
    And neither the player nor the GM got a message
    And the world clock is at tick 1131
    When the player waits
    Then round index is 52
    And world_time is 1132
    And spook verify passes

  Scenario: After quiet heartbeats a restarted host resumes from the last round it wrote
    Given a docks session with a GM and a claimed PC where no habit acts
    When the player waits
    And 20 heartbeats pass with no verb queued
    And the host restarts
    Then the world clock is at tick 1081
    And spook verify passes

  Scenario: The heartbeat keeps the period that world/world.yaml sets
    Given a docks session with a claimed PC where heartbeat_ms is 2000
    When the player queues "travel docks_street"
    And 1999 milliseconds pass on the host's clock
    Then round index is 0
    When 1 millisecond passes on the host's clock
    Then round index is 1
