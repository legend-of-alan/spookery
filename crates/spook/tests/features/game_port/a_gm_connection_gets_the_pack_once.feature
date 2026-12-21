Feature: A GM connection gets the pack in its first status only

  Scenario: A GM on /gm reads the pack in its first status and not in the next, and the same again from the reply to its claim by token
    Given a docks session with a GM on the game port, served in this process
    When the GM reads status
    And the GM reads status
    Then the earlier status holds the pack, and the later one differs only by leaving it out
    When the GM's connection drops
    And the GM connects again and claims with its token
    And the GM reads status
    Then the earlier status holds the pack, and the later one differs only by leaving it out

  Scenario: A GM on /mcp reads the pack in its first status result and not in the next
    Given a docks session with a GM
    When the GM reads status
    And the GM reads status
    Then the earlier status holds the pack, and the later one differs only by leaving it out
