Feature: spook round plays one round

  Scenario: Each spook round runs one round
    Given a docks session
    When the operator runs spook round
    Then the command exits 0
    And round index is 1
