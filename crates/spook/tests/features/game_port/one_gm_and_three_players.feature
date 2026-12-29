Feature: One GM and up to three players

  Scenario: Three players and a GM share one docks session
    Given a docks session
    When three players claim and a GM connects
    Then players is 3
    And the present actors are the three docks PCs

  Scenario: A claim for a held PC changes nothing
    Given a docks session with a claimed PC
    When a second player connects
    Then the claim is refused with "PC_TAKEN"
    And save.yaml is unchanged since the session opened
    And players is 1
    And the present actor is rowan

  Scenario: A GM claim writes nothing, and another GM is refused and disconnected while it is held
    Given a docks session with a GM
    When another GM connects on the game port
    Then the claim is refused with "GM_TAKEN"
    And that GM's connection is closed
    And save.yaml is unchanged since the session opened
    And players is 0

  Scenario: A claim for an NPC is refused
    Given a docks session
    When a player claims mira
    Then the claim is refused with "SCHEMA"
    And save.yaml is unchanged since the session opened

  Scenario: A one-player pack plays
    Given a one-player docks session
    When the player waits
    Then world_time reaches 1081
    And round index is 1
    When a second player connects
    Then the claim is refused with "PC_TAKEN"
    And players is 1

  Scenario: One player drops and the other two stay
    Given a docks session with three claimed PCs
    When the first player releases its claim
    Then players is 2
    And the present actors are harbormouse and wren

  Scenario: A player perceives only the notes left to that PC
    Given a docks session where one PC has a private note
    When three players claim
    Then only that PC's perceive shows the private note

  Scenario: Two players' lines sent before a heartbeat run in one round
    Given a docks session with two claimed PCs
    When both players wait
    Then one round played both waits

  Scenario: An area say reaches only the players in that area
    Given a docks session with two PCs in the shop
    When the shop player speaks to the area
    Then only the shop players receive the speech

  Scenario: A command before a claim is refused
    Given a docks session
    When an unclaimed player waits
    Then the command is refused with "CHOOSE_PC"
    When a player claims an empty id
    Then the claim is refused with "SCHEMA"
    And the claim's reply does not contain "CHOOSE_PC"
