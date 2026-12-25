Feature: A GM connection gets the pack in its login

  Scenario: A GM reads the pack in its login, and again in the login after it claims with its token
    Given a docks session with a GM, served in this process
    Then the GM's login holds the pack
    When the GM reads status
    And the GM reads status
    Then no status the GM read holds the pack
    When the GM's connection drops
    And the GM connects again and claims with its token
    Then the GM's login holds the pack
    And no status the GM read holds the pack
