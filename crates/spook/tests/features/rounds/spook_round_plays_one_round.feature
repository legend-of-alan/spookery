Feature: spook round plays one round

  Scenario: spook round plays one round
    Given a docks session
    When the operator runs spook round
    Then the command exits 0
    And round index is 1
