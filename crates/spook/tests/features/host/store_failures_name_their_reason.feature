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
    And the live journal bundle cannot be read
    And the player waits
    Then the player is refused with "STORE_IO"
    And the host status still shows world_time 1085 and state_rev 1

  Scenario: A journal record changed under the live session is JOURNAL_DIVERGED
    Given a docks session with a claimed PC
    When the player waits
    And the last journal record is changed under the live session
    And the player waits
    Then the player is refused with "JOURNAL_DIVERGED"
