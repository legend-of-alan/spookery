Feature: Verification plays rounds again

  Each journal line records the rows its rounds changed, so replay runs no rule. Verification
  plays the rounds again under the pack files and compares them with the journal.

  Scenario: A rule edit migrates, the next round runs the new rule, and verify says which rounds it did not play again
    Given a docks session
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
    Given a docks session
    And each journal line holds 3 rounds
    When the operator plays 4 rounds
    Then round index is 4
    When a pack file gains a byte
    And the operator runs migrate
    Then the command exits 0
    And stdout is empty

  Scenario Outline: A killed session keeps the rounds a full line or a checkpoint committed, and the next open runs the verification it missed
    Given a docks session
    And each journal line holds <line> rounds
    And checkpoints are taken every <every> rounds
    When a session plays <played> and is killed
    Then round index is <kept>
    When the session is opened again
    And a pack file gains a byte
    And the operator runs migrate
    Then the command exits 0
    And stdout is empty

    Examples:
      | line | every | played   | kept |
      | 3    | 100   | 4 rounds | 3    |
      | 5    | 2     | 3 rounds | 2    |

  Scenario: A verification a crash missed plays every round of a line again when spook round opens the pack, and spook round says once where it failed
    Given a docks session
    And each journal line holds 3 rounds
    When a session plays 4 rounds and is killed
    And what round 2 showed is changed in its line
    And the operator tries a round
    Then the command exits 0
    And spook round says once that verification failed at round 2

  Scenario Outline: A pack edit after a kill migrates and names the rounds no verification can play again
    Given a docks session
    And one round has committed
    When a session plays <played> and is killed
    And a pack file gains a byte
    And the operator runs migrate
    Then the command exits 0
    And stdout says "<unverified> not verified"
    When the operator runs verify
    Then the command exits 0
    And a line of stdout says "<unverified> not verified"

    Examples:
      | played   | unverified      |
      | 1 round  | round 2 was     |
      | 2 rounds | rounds 2-3 were |

  Scenario: Divergence is named by verify, by opening the pack and by spook round
    Given a recorded round that verification plays differently
    Then spook verify names the round and that what it showed differed
    And opening the pack keeps that verification failed at round 1
    When the operator tries a round
    Then the command exits 0
    And spook round says once that verification failed at round 1
