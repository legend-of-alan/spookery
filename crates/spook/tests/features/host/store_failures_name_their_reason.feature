Feature: Store failures name their reason

  Scenario: A tape the disk will not write is STORE_IO
    Given a docks session with a claimed PC
    When the tape cannot be written
    And the player tries to say "hello"
    Then the player is refused with "STORE_IO"
    And round index is 0

  Scenario: A journal bundle the disk will not read is STORE_IO
    Given a docks session with a claimed PC
    When the player waits
    And the open journal bundle cannot be read
    And the player waits
    Then the player is refused with "STORE_IO"
    And the host status still shows world_time 1085 and state_rev 1

  Scenario: A verb refused because the disk would not take the round is not left queued
    Given a docks session with a claimed PC
    When the player waits
    And the open journal bundle cannot be written
    And the player waits
    Then the player is refused with "STORE_IO"
    And the host status shows no queued verb

  Scenario: A round whose journal append fails is refused STORE_IO, and the pack reopens and verifies
    Given a docks session
    And the host serves the pack in this process with a claimed PC
    When the player waits
    And the next fsync of journal bundle 0 fails
    And the player waits
    Then the player is refused with "STORE_IO"
    And round index is 1
    When the host restarts
    Then spook verify passes

  Scenario: A player can repeat a verb once the disk works again
    Given a docks session with a claimed PC
    When the player waits
    And the open journal bundle cannot be written
    And the player waits
    And the open journal bundle can be written again
    And the player waits
    Then the player sees no refused message
    And round index is 2

  Scenario: A journal line changed under the live session is JOURNAL_DIVERGED
    Given a docks session with a claimed PC
    When the player waits
    And the last journal line is changed under the live session
    And the player waits
    Then the player is refused with "JOURNAL_DIVERGED"

  Scenario: A fast-forward round whose fsync fails keeps the committed round, and the travel ends a round later
    A checkpoint every round closes bundle 0 with the travel round, so the fast-forward round
    after it writes bundle 1.

    Given a docks session
    And the two-way path between the shop and the street takes 10 ticks
    And checkpoints are taken every 1 rounds
    And the host serves the pack in this process with a claimed PC
    When the next fsync of journal bundle 1 fails
    And the player travels to "docks_street"
    Then the player sees no refused message
    And round index is 1
    And Rowan is at path:docks_shop.docks_street
    When the player waits
    Then Rowan is at docks_street
    And spook verify passes
