Feature: A claim comes back with its token

  Scenario: A player who drops takes rowan back and catches up
    Given a docks session with a GM where no habit acts
    And a player claimed rowan and got token t1
    And rowan looks and says "back soon"
    When the connection drops without release and 100 host messages of 8 bytes pass
    And the GM queues Aldric's wait and a heartbeat runs it
    And the player reconnects with token t1
    Then it holds rowan again and receives the messages after its last seq
    And the catch-up holds no view and no reply to rowan's own commands
    And the pick said round 0 at tick 1080 and the token claim the round and tick the host has reached
    And a GM intent for rowan is refused while it is held

  Scenario: A dropped claim keeps rowan from another player
    Given a docks session
    And a player claimed rowan and got token t1
    When the connection drops without release
    Then another player's claim on rowan is refused with "PC_TAKEN"
    And status shows players 1 and actors_present "rowan"

  Scenario: A reconnect inside the reconnect window holds rowan until five minutes after its next drop
    Given a docks session with a GM where no habit acts
    And a player claimed rowan and got token t1
    When the connection drops without release
    And 200 seconds pass on the host's clock
    And the player reconnects with token t1
    And 200 seconds pass on the host's clock
    Then another player's claim on rowan is refused with "PC_TAKEN"
    And status shows players 1 and actors_present "rowan"
    When the connection drops without release
    And 310 seconds pass on the host's clock
    Then the GM heard a presence without rowan
    When the player reconnects with token t1
    Then the reconnect is refused with "UNKNOWN_ID"
    And a new player can claim rowan

  Scenario: A released claim's token takes nothing back
    Given a docks session
    And a player claimed rowan and got token t1
    When the player releases rowan
    And the player reconnects with token t1
    Then the reconnect is refused with "UNKNOWN_ID"
    And a GM intent for rowan is accepted

  Scenario Outline: Catch-up holds the newest messages, at most 256 and 48 KiB with the view, and says when older ones are gone
    Given a docks session with a GM where no habit acts
    And a player claimed rowan and got token t1
    When the connection drops without release and <count> host messages of <text_bytes> bytes pass
    And the player reconnects with token t1
    Then it holds rowan again with a gap and the newest <kept> messages
    And rowan can look

    Examples:
      | count | text_bytes | kept |
      | 300   | 8          | 256  |
      | 40    | 4000       | 11   |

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

  Scenario: A GM comes back with its token inside the reconnect window, reads only what it had not read, closes the other GM connection, and keeps the claim past the earlier timer
    Given a docks session with a GM where no habit acts
    And a player claimed rowan and got token t1
    When rowan says "good evening" and the GM reads it
    And the GM stops reading
    And rowan says "anyone there"
    And rowan queues a wait
    And 600 milliseconds pass on the host's clock
    And the GM's connection drops
    And another GM connects on the game port
    And 200 seconds pass on the host's clock
    And the GM connects again and claims with its token
    Then the GM reads the missed say "anyone there", then the round that ran rowan's wait, then a status
    And that status leaves out is_missed_truncated
    And that GM's connection is closed
    When 200 seconds pass on the host's clock
    Then the GM can still say

  Scenario Outline: A GM that missed more than 256 messages or 48 KiB reads the newest, then that older ones were dropped, and keeps its claim
    Given a docks session with a GM where no habit acts
    And a player claimed rowan and got token t1
    When the GM's connection drops
    And rowan says <count> lines of <text_bytes> bytes
    And the GM connects again and claims with its token
    Then the GM reads the newest <kept> missed says, then a status with is_missed_truncated
    And the GM can still say

    Examples:
      | count | text_bytes | kept |
      | 300   | 8          | 256  |
      | 40    | 4000       | 11   |

  Scenario: Another GM cannot take the GM claim while the GM is away, and the claim is released once the window runs out
    Given a docks session with a GM where no habit acts
    And a player claimed rowan and got token t1
    When the GM's connection drops
    And another GM connects on the game port
    Then that GM's login carries no token
    And that GM's status is refused with "NOT_IN_SPEC"
    And that GM's claim with another token is refused with "UNKNOWN_ID"
    When 310 seconds pass on the host's clock
    Then the host console shows "gm claim released"
    And that GM's connection is closed
    When a new GM connects on the game port
    Then that GM's login carries a new token
