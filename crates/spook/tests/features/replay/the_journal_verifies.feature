Feature: The journal verifies

  Scenario: A pack that has never committed verifies
    Given a docks session
    When the operator runs verify
    Then the command exits 0
    And stdout says "replayed 0 lines, state_rev 0"
    And stderr is empty

  Scenario: Twelve rounds verify
    Given a docks session
    When the operator plays 12 rounds
    And the operator runs verify
    Then the command exits 0
    And stdout says the save was replayed
    And stderr is empty

  Scenario: A session whose claims change verifies
    Given a docks session
    When two players play, a GM commits one round, and the players leave
    And the operator runs verify
    Then the command exits 0
    And stdout says the save was replayed
    And stderr is empty

  Scenario: Startup repair verifies
    Given a docks session
    When the host of a claimed PC is killed and restarted
    And the operator runs verify
    Then the command exits 0
    And stdout says the save was replayed
    And stderr is empty

  Scenario: A changed row fails verify
    Given a docks session
    When the operator tries a round
    And a row in round 1's line is changed
    And the operator runs verify
    Then the command exits 1
    And stderr names that record
    And stderr names the first differing save line

  Scenario: A changed row refuses to open with JOURNAL_DIVERGED
    Given a docks session
    When the operator tries a round
    And a row in round 1's line is changed
    And the operator tries a round
    Then the command exits 1
    And stderr is JOURNAL_DIVERGED

  Scenario: Verify leaves the pack unchanged
    Given a docks session
    When the operator tries a round
    And the pack bytes are remembered
    And the operator runs verify
    Then the pack bytes are unchanged

  Scenario: Verify from a pre-round copy
    Given a docks session
    When the pack is copied before the round
    And the operator tries a round
    And the replay base is removed
    And the operator runs verify from that copy
    Then the command exits 0
    And stdout says "replayed 1 lines, state_rev 1"
    And stderr is empty

  Scenario: An empty directory is not a pack
    Given an empty directory
    When the operator runs verify
    Then the command exits 1
    And stderr is NOT_IN_SPEC
