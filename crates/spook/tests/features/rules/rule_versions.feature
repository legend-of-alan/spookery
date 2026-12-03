Feature: Rule versions

  Scenario: A save from older rules is refused
    Given a save from older rules
    When spook run or spook verify opens it
    Then it refuses with RULES_REV_MISMATCH and says to start a fresh save
