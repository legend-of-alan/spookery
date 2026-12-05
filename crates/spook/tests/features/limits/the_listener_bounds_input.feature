Feature: The listener bounds input

  Scenario: A message over the cap is refused and the connection stays usable
    Given a docks session with a claimed PC
    When the player sends a message over the cap
    Then the player is refused with "LINE_TOO_LONG"
    And the player can wait

  Scenario: A 1 MiB message closes the socket and the save is unchanged
    Given a docks session
    When a socket sends a 1 MiB message
    Then the socket was closed without a reply
    And save.yaml is unchanged since the session opened
    And a player can claim and wait

  Scenario: An HTTP body over 1 MiB is refused and the GM role stays free
    Given a docks session
    When an HTTP body over 1 MiB is posted
    Then the response status is 413
    And a new GM can connect

  Scenario: A binary message is refused and the connection stays usable
    Given a docks session with a claimed PC
    When the player sends a binary message
    Then the player is refused with "SCHEMA"
    And the player can wait

  Scenario: A socket that sends nothing is closed after the hello timeout
    Given a docks session
    When a socket connects and sends nothing
    Then the socket is closed before the hello
    And save.yaml is unchanged since the session opened

  Scenario: A flood is limited and another player still commits
    Given a docks session with two claimed PCs
    When one player sends 200 lines as fast as it can
    Then the committed rounds stay within the rate allowance
    And the other player's line commits before the flood's burst is spent

  Scenario: A player who stops reading is dropped
    Given a docks session
    When one player stops reading and the GM says many lines
    Then that player is disconnected and still holds its PC
    And the other player keeps receiving messages
