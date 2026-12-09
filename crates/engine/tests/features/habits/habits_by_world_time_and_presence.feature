Feature: Habits by world time and presence

  Scenario: The evening round leaves the door note in the shop, the oil on the shelf, and Mira in her rooms
    When the evening round runs with Rowan away
    Then the shop holds 4 lamp oil
    And mira is in mira_rooms
    And the notes left are "note_ledger_short note_mira_door"
    And the door note is left in docks_shop

  Scenario: The morning restock fills the shelf while Mira stays in her rooms
    Given the shop opens in the morning with the note already left
    And mira is in mira_rooms
    When an empty round plays
    Then the shop holds 8 lamp oil
    And mira is in mira_rooms
    And the notes left are "note_ledger_short note_mira_door"

  Scenario: Outside shop hours the oil and the notes stay
    When an off-hours round runs with the note already left
    Then the shop holds 4 lamp oil
    And the notes left are "note_ledger_short note_mira_door"

  Scenario: A player in the shop keeps Mira still
    When Rowan stands with Mira during shop hours
    Then the shop holds 4 lamp oil
    And the notes left are "note_ledger_short note_mira_door"
    And mira has not acted

  Scenario: The GM restocks while Rowan is in the shop
    When the GM queues Mira's restock in front of Rowan
    Then the shop holds 8 lamp oil
    And the notes left are "note_ledger_short note_mira_door"

  Scenario: A GM intent whose id equals a habit's is refused when queued, and the other players' moves still land
    Given Mira's restock habit runs in the next round
    And Rowan has queued a verb
    When the GM queues an intent whose id is that habit's id for the next round
    Then the GM's queue is refused SCHEMA
    And the GM intent is not queued
    When the round plays
    Then Rowan's verb lands
    And Mira's restock runs

  Scenario: A queued door note for Rowan sorts ahead of an unclaimed wait
    When the GM queues the door note ahead of a wait
    Then the door note is addressed to rowan
    And bram has not acted

  Scenario: An NPC walking toward a claimed PC plays before an NPC who waits
    Given the docks pack allows 1 intent per round
    And the stair door stands open
    When Bram and Aldric wait and then Mira travels through the "stairs" exit
    Then Mira's travel is picked ahead of both waits
    And Mira has visited the Docks Shop

  Scenario: A queued wait aimed at a present player is picked ahead of an earlier wait
    Given the docks pack allows 1 intent per round
    When Harbormouse waits and then Wren waits to Rowan while Rowan is present
    Then Wren's wait is picked ahead of Harbormouse's

  Scenario: A busy Mira does not restock or act, and Bram does not act either
    When Mira is busy and a round runs
    Then the shop holds 4 lamp oil
    And mira has not acted
    And bram has not acted

  Scenario: Fifty NPCs stay inside the round budget
    When fifty NPCs share one round
    Then round 1 is committed and between 1 and 8 of the 50 NPCs acted in it

  Scenario: Mira's restock adds lamp_oil to docks_shop's items, capped by max
    When the morning round runs and the shelf already holds 6 lamp oil
    Then the shop holds 8 lamp oil
