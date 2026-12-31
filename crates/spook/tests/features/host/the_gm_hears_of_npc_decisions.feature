Feature: The GM hears when an NPC's habits leave its choice open

  Scenario Outline: The first tick beside a player reports a tie or no habit to run, the next two do not, and a clear best is never reported
    Given a docks session with a GM and a claimed PC beside Mira, whose habits <habits>
    When 3 heartbeats pass with no verb queued
    Then the GM heard of the rounds and NPC decisions "<heard>"

    Examples:
      | habits       | heard                |
      | tie          | 1 mira tie, 2, 3     |
      | cannot run   | 1 mira no_habit      |
      | have a best  | 1, 2, 3              |

  Scenario: An empty tick tells the GM alone, 50 rounds after the last report, and writes nothing
    Given a docks session with a GM and a claimed PC beside Mira, whose habits cannot run
    When 1 heartbeats pass with no verb queued
    And the state directory is remembered
    And 55 heartbeats pass with no verb queued
    Then the GM heard of the rounds and NPC decisions "51 mira no_habit"
    And the player got no message
    And the state directory is unchanged

  Scenario: NPCs whose choices are due together share one report
    Given a docks session with a GM and a claimed PC beside Mira and Aldric, whose habits cannot run
    When 60 heartbeats pass with no verb queued
    Then the GM heard of the rounds and NPC decisions "1 aldric no_habit mira no_habit, 51 aldric no_habit mira no_habit"

  Scenario: An NPC that acted is reported 50 rounds after its act, also after the host restarts
    Given a docks session with a GM and a claimed PC beside Mira, whose habits cannot run
    When the GM queues "wait" for "mira"
    And the next heartbeat runs a round
    And the host restarts
    And a GM connects on the game port
    And a player claims a PC
    And 55 heartbeats pass with no verb queued
    Then the GM heard of the rounds and NPC decisions "51 mira no_habit"

  Scenario: A busy NPC is reported on its first free tick
    Given a docks session with a GM and a claimed PC beside Mira, whose habits cannot run
    When the GM queues "nap" for "mira"
    And the next heartbeat runs a round
    And 70 heartbeats pass with no verb queued
    Then the GM heard of the rounds and NPC decisions "60, 61 mira no_habit"

  Scenario: A player who comes back finds the 50 rounds still running
    Given a docks session with a GM and a claimed PC beside Mira, whose habits cannot run
    When 1 heartbeats pass with no verb queued
    And Rowan's player leaves and comes back 10 ticks later, with Harbormouse claimed
    And 60 heartbeats pass with no verb queued
    Then the GM heard of the rounds and NPC decisions "51 mira no_habit"

  Scenario: A player who comes back after the 50 rounds brings the report on the next tick
    Given a docks session with a GM and a claimed PC beside Mira, whose habits cannot run
    When 1 heartbeats pass with no verb queued
    And Rowan's player leaves and comes back 60 ticks later, with Harbormouse claimed
    And 10 heartbeats pass with no verb queued
    Then the GM heard of the rounds and NPC decisions "62 mira no_habit"

  Scenario: A GM who joins late hears of a choice left open before
    Given a docks session with a claimed PC beside Mira, whose habits cannot run
    When 5 heartbeats pass with no verb queued
    And a GM connects on the game port
    And 1 heartbeats pass with no verb queued
    Then the GM heard of the rounds and NPC decisions "6 mira no_habit"
