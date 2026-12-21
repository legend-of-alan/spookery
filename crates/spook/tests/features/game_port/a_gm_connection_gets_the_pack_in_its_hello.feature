Feature: A GM connection gets the pack in its hello

  Scenario: A GM on /gm reads the pack in its hello, and again in the hello after it claims with its token
    Given a docks session with a GM on the game port, served in this process
    Then the GM's hello holds the pack
    When the GM reads status
    And the GM reads status
    Then no status the GM read holds the pack
    When the GM's connection drops
    And the GM connects again and claims with its token
    Then the GM's hello holds the pack
    And no status the GM read holds the pack

  Scenario: A GM on /mcp reads the pack in its event stream's hello, and no status holds it
    Given a docks session with a GM
    Then the GM's hello holds the pack
    When the GM reads status
    And the GM reads status
    Then no status the GM read holds the pack
