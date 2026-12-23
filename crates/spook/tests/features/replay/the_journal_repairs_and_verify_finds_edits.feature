Feature: Startup repairs the journal and verify finds any edit

  Scenario: A torn end is cut off on startup and every complete round stays
    Given a docks session
    When the operator plays 3 rounds
    And the open bundle gains a torn end
    And the session is opened again
    Then the torn end is gone
    And round index is 3
    And spook verify passes

  Scenario: Startup does not open a closed bundle
    Given a docks session
    And checkpoints are taken every 2 rounds
    When the operator plays 5 rounds
    And every closed bundle is made unreadable
    Then the session still opens

  Scenario Outline: An edited, removed or swapped line or bundle, checkpoint or save fails verification
    Given a docks session
    And checkpoints are taken every <every> rounds
    When the operator plays <rounds> rounds
    And <edit>
    And the operator runs <command>
    Then the command exits 1
    And stderr names <edited_part>

    Examples:
      | every | rounds | edit                                                                        | command      | edited_part                   |
      | 2     | 4      | one line in a closed bundle is changed                                      | verify       | that line                     |
      | 2     | 5      | one line in the open bundle is changed                                      | quick verify | that line                     |
      | 2     | 5      | one line in the open bundle is changed                                      | verify       | that line                     |
      | 2     | 5      | the intents of the last line in the open bundle are changed                 | verify       | that line                     |
      | 100   | 3      | the second line of the open bundle is removed                               | verify       | that line                     |
      | 100   | 3      | the last two lines of the open bundle are swapped                           | verify       | that line                     |
      | 2     | 6      | the first closed checkpoint file is changed                                 | verify       | that bundle                   |
      | 2     | 6      | the middle closed bundle is removed                                         | quick verify | the missing line              |
      | 2     | 6      | the middle closed bundle is removed                                         | verify       | the missing line              |
      | 2     | 6      | the first closed bundle is removed                                          | quick verify | the missing line              |
      | 2     | 6      | the first closed bundle is removed                                          | verify       | the missing line              |
      | 2     | 6      | the middle closed bundle is swapped for one from a copy where rowan travels | verify       | the next checkpoint           |
      | 2     | 2      | the shop's lamp oil is hand edited to 2                                     | verify       | the first differing save line |
      | 2     | 2      | the shop's lamp oil is hand edited to 2                                     | quick verify | the first differing save line |

  Scenario: A missing save.yaml is rebuilt from the bundles
    Given a docks session
    And checkpoints are taken every 2 rounds
    When the operator plays 4 rounds
    And save.yaml is removed
    And the operator rebuilds the save
    Then the save hash matches the latest checkpoint

  Scenario: Quick verification reports the latest bundle
    Given a docks session
    And checkpoints are taken every 2 rounds
    When the operator plays 5 rounds
    And the operator runs quick verify
    Then the command exits 0
    And stdout says the save was replayed

  Scenario: A bundle left open after its checkpoint is closed on the next round, and verify exits 0
    Given a docks session
    And checkpoints are taken every 2 rounds
    When the operator plays 2 rounds
    And the closed bundle is written back as the open bundle
    And the operator plays a round
    Then journal bundle 0 is closed
    When the operator runs verify
    Then the command exits 0

  Scenario: An open bundle beside its gzip is removed on open, and verify exits 0
    Given a docks session
    And checkpoints are taken every 2 rounds
    When the operator plays 2 rounds
    And the closed bundle is copied back beside its gzip as an open bundle
    And the session is opened again
    Then journal bundle 0 is closed
    When the operator runs verify
    Then the command exits 0

  Scenario: A checkpoint whose save did not land passes verify and is written by the next round
    Given a docks session
    And checkpoints are taken every 2 rounds
    When the operator plays a round
    And the save is kept
    And the operator plays a round
    And save.yaml and the checkpoint file are rolled back
    Then spook verify passes
    And spook verify --quick passes
    When the operator plays a round
    Then the save hash matches the latest checkpoint
    When the operator runs verify
    Then the command exits 0

  Scenario: A pack that does not set checkpoint_every checkpoints every 100 rounds
    Given a docks session that has played 99 rounds
    When the operator runs quick verify
    Then stdout says "replayed 99 lines, state_rev 99"
    When the operator plays 2 rounds
    And the operator runs quick verify
    Then stdout says "replayed 1 lines, state_rev 101"
