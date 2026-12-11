Feature: The journal trims rounds older than --trim-after

  With --trim-after N, each checkpoint deletes whole closed bundles, oldest
  first, while the closed bundles left still hold at least N rounds. The
  checkpoint that ended the last deleted bundle becomes the base.

  Scenario Outline: spook round keeps whole bundles holding at least the last N rounds, and they verify and rebuild the save
    Given a docks session
    And checkpoints are taken every 2 rounds
    When the operator plays 12 rounds with "<flags>"
    Then the journal holds rounds <first> to <last> in <bundles> closed bundles and no open bundle
    And the base is the save at round <base_round>
    And no checkpoint file is older than the base
    And the pack has <checkpoints> checkpoint files
    And spook verify passes
    When the session is opened again
    Then round index is 12
    When save.yaml is removed
    And the operator rebuilds the save
    Then the save hash matches the latest checkpoint

    Examples:
      | flags           | first | last | bundles | base_round | checkpoints |
      | --trim-after 5  | 7     | 12   | 3       | 6          | 4           |
      | --trim-after 1  | 11    | 12   | 1       | 10         | 2           |
      | --trim-after 20 | 1     | 12   | 6       | 0          | 6           |
      |                 | 1     | 12   | 6       | 0          | 6           |

  Scenario: Over 80 rounds the kept rounds stay between N and N plus a bundle, and the files stop growing
    Given a docks session
    And checkpoints are taken every 2 rounds
    When the session plays 80 rounds trimming after 5
    Then after every checkpoint the closed bundles held the last 5 rounds or every round played, and at most 6 rounds
    And the journal and checkpoint files numbered the same after round 40 as after round 80
    And spook verify passes

  Scenario Outline: A trim that fails partway past the verified line keeps the round, the pack opens and verifies the kept lines, and the next trim finishes
    Given a docks session
    And checkpoints are taken every 2 rounds
    And the session has played 2 rounds and been verified
    When <fault>
    And the session plays 6 rounds trimming after 3
    Then round index is 8
    And the armed fault has fired
    And <left>
    And spook verify passes
    And spook verify --quick passes
    And the pack opens with no divergence
    And verification has passed through round 8
    When the session plays 2 rounds trimming after 3
    Then the journal holds rounds 7 to 10 in 2 closed bundles and no open bundle
    And the base is the save at round 6
    And no checkpoint file is older than the base
    And spook verify passes

    Examples:
      | fault                                                   | left                                          |
      | the write of the base fails once                        | the base is the save at round 4               |
      | the delete of bundle-0001.jsonl.gz fails once           | bundle-0001.jsonl.gz is still there           |
      | the delete of the checkpoint file of round 2 fails once | the checkpoint file of round 2 is still there |

  Scenario: Rounds no verification can play again are still named after a trim deletes the verified line
    Given a docks session
    And checkpoints are taken every 2 rounds
    And the session has played 2 rounds and been verified
    When the session plays 6 rounds trimming after 3
    And a pack file gains a byte
    And the operator runs verify
    Then the command exits 0
    And a line of stdout says "rounds 5-8 were not verified"

  Scenario: A checkpoint file that does not match its line stops the trim and keeps the base
    Given a docks session
    And checkpoints are taken every 2 rounds
    When the session plays 4 rounds trimming after 1
    And the checkpoint file of round 4 is changed
    And the base bytes are remembered
    And the session plays 2 rounds trimming after 1
    Then round index is 6
    And the base bytes are unchanged
    And the journal holds rounds 3 to 6 in 2 closed bundles and no open bundle
