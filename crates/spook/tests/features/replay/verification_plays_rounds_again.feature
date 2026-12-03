Feature: Verification plays rounds again

  Each journal line records the rows its rounds changed, so replay runs no rule. Verification
  plays the rounds again under the pack files and compares them with the journal.

  Scenario: A rule edit migrates, the next round runs the new rule, and verify says which rounds it did not play again
    Given a docks table
    When the operator plays 2 rounds
    And Mira restocks lamp oil all day
    And the operator runs migrate
    Then the command exits 0
    And stdout is empty
    When the operator tries a round
    Then the command exits 0
    And the shop has 8 lamp oil
    When the operator runs verify
    Then the command exits 0
    And a line of stdout says "rounds 1-2 were not played again: the pack changed after them"

  Scenario: spook round commits its pending line when it closes, and verification reaches it
    Given a docks table
    And each journal line holds 3 rounds
    When the operator plays 4 rounds
    Then round index is 4
    When a pack file gains a byte
    And the operator runs migrate
    Then the command exits 0
    And stdout is empty

  Scenario: A killed session loses only its pending rounds, and the next open runs the verification it missed
    Given a docks table
    And each journal line holds 3 rounds
    When a session plays 4 rounds and is killed
    Then round index is 3
    When the table is opened again
    And a pack file gains a byte
    And the operator runs migrate
    Then the command exits 0
    And stdout is empty

  Scenario: A verification a crash missed fails when spook round opens the pack, and spook round says so once
    Given a docks table
    And each journal line holds 3 rounds
    When a session plays 4 rounds and is killed
    And what round 1 showed is changed in its record
    And the operator tries a round
    Then the command exits 0
    And spook round says once that the rules check failed at round 1

  Scenario: A pack edit after a kill migrates and names the rounds no verification can play again
    Given a docks table
    And one round has committed
    When a session plays 2 rounds and is killed
    And a pack file gains a byte
    And the operator runs migrate
    Then the command exits 0
    And stdout says "rounds 2-3 were not rules-checked"
    When the operator runs verify
    Then the command exits 0
    And a line of stdout says "rounds 2-3 were not rules-checked"

  Scenario: Divergence is named by verify and by spook round
    Given a recorded round that verification plays differently
    Then spook verify names the round and that what it showed differed
    When the operator tries a round
    Then the command exits 0
    And spook round says once that the rules check failed at round 1
