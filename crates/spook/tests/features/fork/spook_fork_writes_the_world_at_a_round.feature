Feature: spook fork writes the world at a round into a new pack

  Scenario: A fork is the world after its round, plays on as the live world did, and takes a rule edit after a migrate, leaving the live pack as it was
    Given a docks session
    And checkpoints are taken every 2 rounds
    When the operator plays 3 rounds
    And the world after round 3 is remembered
    And the operator plays 1 rounds
    And the world after round 4 is remembered
    And the operator plays 1 rounds
    And the pack bytes are remembered
    And the operator forks the pack at round 3
    Then the command exits 0
    And stdout names the fork at round 3 and its next steps
    And the pack bytes are unchanged
    And the fork holds the pack files and one save
    And the fork is the world after round 3, stamped when it forked
    When the operator plays a round on the fork
    Then the command exits 0
    And the fork is the world after round 4 but for its stamp
    When a rule file of the fork gains a byte
    And the operator plays a round on the fork
    Then the command exits 1
    And stderr names PACK_REV_MISMATCH
    When the operator migrates the fork
    And the operator plays a round on the fork
    Then the command exits 0
    And the fork is at round 5
    And spook verify passes on the fork
    And the pack bytes are unchanged

  Scenario: An operator undoes a stretch offline by forking the pack back to its path
    Given a docks session
    When the operator plays 3 rounds
    And the pack is moved aside and forked back to its path at round 1
    Then the command exits 0
    When the fork is served in this process
    And the wake timer passes one interval with nobody in the session
    Then the fork is at round 1
    When rowan claims, waits and the round commits
    Then the fork is at round 2
    And the moved-aside pack still opens at round 3

  Scenario: A fork beside a running host holds the rounds committed when it read, and the host commits on
    Given a docks session
    When spook run serves the pack
    And rowan claims, waits and the round commits
    And the operator forks the pack at round 1
    Then the command exits 0
    And the fork is at round 1
    When rowan waits and the round commits
    Then the pack is at round 2

  Scenario: A fork of a journal with a torn end forks its complete lines and leaves the repair to the live pack
    Given a docks session
    When the operator plays 2 rounds
    And the open bundle gains a torn end
    And the pack bytes are remembered
    And the operator forks the pack at round 2
    Then the command exits 0
    And the pack bytes are unchanged
    And the fork is at round 2
    When the operator tries a round
    Then the torn end is gone

  Scenario: A fork takes a migrate with it only from the last round before the migrate
    Given a docks session
    When the operator plays 2 rounds
    And a pack file gains a byte
    And the operator runs migrate
    And the operator forks the pack at round 2
    And the operator plays a round on the fork
    Then the command exits 0
    When the operator forks the pack at round 1
    And the operator plays a round on the fork
    Then the command exits 1
    And stderr names PACK_REV_MISMATCH
    When the operator migrates the fork
    And the operator plays a round on the fork
    Then the command exits 0
    And spook verify passes on the fork

  Scenario: A pack that has played no round forks at its base round and writes nothing in the pack
    Given a docks session
    When the pack bytes are remembered
    And the operator forks the pack at round 0
    Then the command exits 0
    And the pack bytes are unchanged
    When the operator plays a round on the fork
    Then the command exits 0
    And the fork is at round 1

  Scenario: A pack whose rule files no longer load still forks
    Given a docks session
    When the operator plays 1 rounds
    And the pack file rules/verbs.yaml no longer loads
    And the operator forks the pack at round 1
    Then the command exits 0
    And the fork holds the pack files and one save

  Scenario: A fork inside a line of several rounds names the round it reached, and a round past the tip is refused
    Given a docks session
    And each journal line holds 2 rounds
    When a session plays 4 rounds and closes
    And the operator forks the pack at round 3
    Then the command exits 0
    And stdout names the fork at round 2 and its next steps
    And the fork is at round 2
    When the operator forks the pack at round 5
    Then the command exits 1
    And stderr shows "round 5 is not in the journal [NOT_IN_SPEC]"
    And no fork was written

  Scenario: A round inside old bundles a crashed trim left beside the base is refused, and the base's round forks
    Given a docks session
    And checkpoints are taken every 2 rounds
    When the operator plays 4 rounds
    And a crashed trim left the checkpoint at round 2 as the base
    And the operator forks the pack at round 1
    Then the command exits 1
    And stderr shows "round 1 is not in the journal [NOT_IN_SPEC]"
    And no fork was written
    When the operator forks the pack at round 2
    Then the command exits 0
    And the fork is at round 2

  Scenario Outline: A fork into <target> is refused and writes nothing
    Given a docks session
    When the operator plays 1 rounds
    And the pack bytes are remembered
    And the operator forks the pack at round 1 into <target>
    Then the command exits 1
    And stderr names "<refusal>"
    And the pack bytes are unchanged
    And the fork's directory is as it was

    Examples:
      | target                      | refusal            |
      | a non-empty directory       | is not empty       |
      | a file                      | is not a directory |
      | a directory with no parent  | does not exist     |
      | the pack's rules/fork       | is inside          |
      | the pack's rules/fork/inner | is inside          |
