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
    And the host status still shows world_time 1081 and state_rev 1

  Scenario: A verb refused because the disk would not take the round is not left queued
    Given a docks session with a GM and a claimed PC
    When the player waits
    And the open journal bundle cannot be written
    And the player waits
    Then the player is refused with "STORE_IO"
    And the GM is refused with "STORE_IO"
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

  Scenario: A round with nothing queued that the disk will not take runs once the disk is back
    Given a docks session
    And a travel takes 2 ticks
    And the host serves the pack in this process with a claimed PC
    When the player travels to "docks_street"
    And the open journal bundle cannot be written
    And a heartbeat passes
    And a heartbeat passes
    Then the player sees no refused message
    And the host console shows "round not committed: STORE_IO" once
    When the open journal bundle can be written again
    Then Rowan is at docks_shop
    When a heartbeat passes
    Then Rowan is at docks_street
    And spook verify passes
