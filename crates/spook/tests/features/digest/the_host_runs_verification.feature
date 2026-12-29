Feature: The host runs verification

  Scenario: A failed verification is reported once until the host stops, again when it opens the pack, and play goes on
    Given a docks session with checkpoint_every set to 2 and "rowan" claimed
    And "rowan" has waited once
    When round 1's intents are taken out of its line
    And "rowan" has waited once
    Then the host says verification failed at round 1
    When "rowan" waits 2 times, each round printed
    Then the host has said once that verification failed at round 1
    And the host stops having said once that verification failed at round 1
    When the host stops and starts again
    Then the host says verification failed at round 1

  Scenario: A verification the host cannot run is reported on the host console, and play goes on
    Given a docks session with checkpoint_every set to 1 and "rowan" claimed
    And the verified ref cannot be written
    When "rowan" has waited once
    Then the host says verification not run: STORE_IO
    And "rowan" has waited once

  Scenario: A different divergence found when the host stops is reported after the one found when it opened the pack
    Given a docks session with checkpoint_every set to 2 and "rowan" claimed
    And "rowan" has waited once
    When round 1's intents are taken out of its line
    And the host stops and starts again
    Then the host says verification failed at round 1
    When what round 1 showed is changed in its line
    Then the host stops having said two different divergences at round 1

  Scenario: spook run --trim-after trims the journal, and the host's verification passes over what is kept
    Given a docks session with checkpoint_every set to 2, spook run given "--trim-after 1", and "rowan" claimed
    When "rowan" waits 4 times, each round printed
    And the operator stops the host
    Then the journal is trimmed to one closed bundle, and verification has passed through the latest checkpoint

  Scenario: Stopping the host commits the rounds its journal line had not yet written
    Given a docks session with commit_every set to 3 and "rowan" claimed
    When "rowan" waits 4 times, each round printed
    And the operator stops the host
    Then round index is 4
