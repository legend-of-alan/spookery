Feature: A claim comes back with its token

  Scenario: A player who drops takes rowan back and catches up
    Given a docks session with a GM
    And a player claimed rowan and got token t1
    And rowan looks and says "back soon"
    When the connection drops without release and 100 host messages pass
    And the GM commits a round of Aldric's wait
    And the player reconnects with token t1
    Then it holds rowan again and receives the messages after its last seq
    And the catch-up holds no view and no reply to rowan's own commands
    And the pick said round 0 at tick 1080 and the token claim round 1 at tick 1085
    And a GM intent for rowan is refused while it is held

  Scenario: A dropped claim keeps rowan from another player
    Given a docks session
    And a player claimed rowan and got token t1
    When the connection drops without release
    Then another player's claim on rowan is refused with "PC_TAKEN"
    And status shows players 1 and actors_present "rowan"

  Scenario: A claim whose connection stayed gone past the grace period is released
    Given a docks session with a GM, served in this process
    And a player claimed rowan and got token t1
    When the connection drops without release
    And 300 seconds pass on the host's clock
    Then the GM heard a presence without rowan
    When the player reconnects with token t1
    Then the reconnect is refused with "UNKNOWN_ID"
    And a new player can claim rowan

  Scenario: A reconnect inside the grace period keeps the claim until its next drop lapses
    Given a docks session with a GM, served in this process
    And a player claimed rowan and got token t1
    When the connection drops without release
    And 200 seconds pass on the host's clock
    And the player reconnects with token t1
    And the connection drops without release
    And 200 seconds pass on the host's clock
    Then another player's claim on rowan is refused with "PC_TAKEN"
    And status shows players 1 and actors_present "rowan"
    When 100 seconds pass on the host's clock
    Then the GM heard a presence without rowan

  Scenario: A released claim's token takes nothing back
    Given a docks session
    And a player claimed rowan and got token t1
    When the player releases rowan
    And the player reconnects with token t1
    Then the reconnect is refused with "UNKNOWN_ID"
    And a GM intent for rowan is accepted

  Scenario: Catch-up keeps the newest 256 messages and says when older ones are gone
    Given a docks session with a GM
    And a player claimed rowan and got token t1
    When the connection drops without release and 300 host messages pass
    And the player reconnects with token t1
    Then it holds rowan again with a gap and the newest 256 messages

  Scenario: A player who quits play gives rowan back
    Given a docks session
    When play joins the session on a free loopback address
    And play's input ends
    Then play exits 0
    And a new player can claim rowan

  Scenario: Play takes rowan back after the host drops its connection
    Given a docks session
    When play joins the session on a free loopback address
    And play says a line over the message cap
    Then play shows the shop again as rowan
    And status shows players 1 and actors_present "rowan"
