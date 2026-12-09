Feature: The game port speaks one message envelope

  Scenario: A command the host does not know is refused in a numbered reply
    Given a docks session
    When a player connects to the game port
    Then the hello lists the version and the commands travel, say, look, claim, release
    When it sends {"id":"c1","payload":{"kind":"fly"}}
    Then it gets {"seq":1,"reply_to":"c1","payload":{"kind":"refused","code":"SCHEMA"}}

  Scenario: A GM drives a session on the game port
    Given a docks session with a claimed PC
    When a GM connects on the game port
    And the player waits
    Then the WebSocket GM hears the wait queued under the player's reply seq
    When the WebSocket GM commits
    Then the WebSocket GM gets the round and then the commit reply
    And the player hears that round under the same seq
    When the WebSocket GM says "good evening"
    Then the WebSocket GM's reply is its own speech
    And the player hears the GM say "good evening"
    When the WebSocket GM releases the claim
    Then the WebSocket GM is told the role is free
    And every message the WebSocket GM got after the hello has a larger seq
