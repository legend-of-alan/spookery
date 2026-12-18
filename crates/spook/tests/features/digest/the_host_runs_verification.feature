Feature: The host runs verification

  Scenario: A failed verification is reported once until spook run stops, again when it opens the pack, and play goes on
    Given a docks session with checkpoint_every set to 2 and "rowan" claimed
    And "rowan" has waited once
    When round 1's intents are taken out of its line
    And "rowan" has waited once
    Then the host says verification failed at round 1
    When "rowan" waits 2 times, each round printed
    Then the host has said once that verification failed at round 1
    And spook run stops having said once that verification failed at round 1
    When spook run stops and starts again
    Then the host says verification failed at round 1

  Scenario: A verification the host cannot run is reported on the host console, and play goes on
    Given a docks session with checkpoint_every set to 1 and "rowan" claimed
    And the verified ref cannot be written
    When "rowan" has waited once
    Then the host says verification not run: STORE_IO
    And "rowan" has waited once

  Scenario: A different divergence found when spook run stops is reported after the one found when it opened the pack
    Given a docks session with checkpoint_every set to 2 and "rowan" claimed
    And "rowan" has waited once
    When round 1's intents are taken out of its line
    And spook run stops and starts again
    Then the host says verification failed at round 1
    When what round 1 showed is changed in its line
    Then spook run stops having said two different divergences at round 1

  Scenario: spook run --trim-after trims the journal, and the host's verification passes over what is kept
    Given a docks session with checkpoint_every set to 2, spook run given "--trim-after 1", and "rowan" claimed
    When "rowan" waits 4 times, each round printed
    And the operator stops spook run
    Then the journal holds rounds 3 to 4 in 1 closed bundles and no open bundle
    And verification has passed through round 4

  Scenario: Stopping spook run commits the rounds its journal line had not yet written
    Given a docks session with commit_every set to 3 and "rowan" claimed
    When "rowan" waits 4 times, each round printed
    And the operator stops spook run
    Then round index is 4
