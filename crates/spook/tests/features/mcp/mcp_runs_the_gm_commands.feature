Feature: /mcp runs the GM commands

  Scenario: A GM on /mcp and a GM on WebSocket see the same messages
    Given an AI GM on /mcp and a plain GM client on WebSocket
    When each sends travel for an unheld npc and commits
    Then both see the same messages and the same refusals

  Scenario: A GM on /mcp reads what a player said in its next tool result, and reads it once
    Given a docks session with a GM and a claimed PC
    When the player says "the door is open"
    Then the GM's next status result lists that say before its reply, and the result after it lists no say
    When the GM's MCP session ends
    Then the GM's event stream carried only the hello
