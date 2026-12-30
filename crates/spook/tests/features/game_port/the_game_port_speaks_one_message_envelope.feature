Feature: The game port speaks one message envelope

  Scenario: A command the host does not know is refused in a numbered reply
    Given a docks session
    When a player connects to the game port
    Then the login lists the version and the commands travel, say, look, claim, release
    When it sends {"id":"c1","payload":{"kind":"fly"}}
    Then it gets {"seq":1,"reply_to":"c1","payload":{"kind":"refused","code":"SCHEMA"}}

  Scenario: A GM drives a session on the game port
    Given a docks session with a claimed PC
    When a GM connects on the game port
    And the player queues "wait"
    Then the GM hears the wait queued under the player's reply seq
    When the next heartbeat runs a round
    Then the GM gets the round with a report of the player's wait
    And the player hears that round under the same seq, without the report
    When the GM says "good evening" to the session
    Then the GM's reply is its own speech
    And the player hears the GM say "good evening"
    When the GM releases its claim and stays connected
    Then the GM is told the role is free
    And every message the GM got after the login has a larger seq
