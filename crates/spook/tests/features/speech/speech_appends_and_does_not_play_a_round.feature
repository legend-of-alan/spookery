Feature: Speech appends to the tape and does not play a round

  Scenario Outline: A player's line goes to the actor it is said to, or else to the session
    Given a docks session with a claimed PC
    When the player says <line>
    Then the tape contains the text "<text>"
    And the tape line is said to <audience>
    And save.yaml is unchanged since the session opened
    And state_rev is unchanged
    And the host status shows no queued verb
    And round index is 0

    Examples:
      | line                     | text              | audience           |
      | "hello"                  | hello             | the session        |
      | "good evening" to aldric | good evening      | the actor "aldric" |
      | "good evening mira"      | good evening mira | the session        |

  Scenario: A player says a line to the area
    Given a docks session with a claimed PC
    When the player says "the lamp is lit" to the area
    Then the tape contains the text "the lamp is lit"
    And the tape line is said to the area "docks_shop"
    And save.yaml is unchanged since the session opened
    And the host status shows no queued verb
    And round index is 0

  Scenario: Say to aldric while no PC is claimed
    Given a docks session
    When say to aldric is submitted on an empty session saying "good evening"
    Then the tape contains the text "good evening"
    And the tape line is said to the actor "aldric"
    And save.yaml matches the bytes from before the line
    And round index is 0

  Scenario Outline: A rejoining player gets the newest speech, at most 20 lines and 48 KiB with the view
    Given a docks session with "rowan" claimed
    And the GM has said <count> lines of <text_bytes> bytes to "rowan"
    When "rowan" leaves and claims again
    Then the replayed lines are the newest <kept>, in order
    And the replayed lines ride in the claim's reply
    And rowan can look

    Examples:
      | count | text_bytes | kept |
      | 300   | 8          | 20   |
      | 20    | 4000       | 11   |

  Scenario: Speech for someone else doesn't use up the replay window
    Given a docks session with "rowan" and "wren" claimed
    And the GM has said 300 lines to "wren" and then 3 lines to "rowan"
    When "rowan" leaves and claims again
    Then "rowan" gets exactly those 3 lines, in order

  Scenario: A full tape takes a new line, and a rejoining player gets it
    Given a docks session with "rowan" claimed
    And the tape already holds a full 1 MiB of old speech
    When the player says "still here"
    And "rowan" leaves and claims again
    Then the newest replayed line is "still here"

  Scenario: A line the GM says as Aldric with no audience goes to the area where Aldric stands
    Given a docks session with "rowan" claimed
    When the GM says "Mind the counter." as "aldric" and names no audience
    Then "rowan" reads "Aldric: Mind the counter." under the GM's seq
    And the tape line is said to the area "docks_shop"

  Scenario Outline: The GM can't speak as a PC, a missing actor or an NPC somewhere else
    Given a docks session with "rowan" claimed
    When the GM says "hello" to the area "docks_shop" as "<speaker>"
    Then that say is refused SCHEMA and nothing was written

    Examples:
      | speaker |
      | rowan   |
      | nobody  |
      | mira    |

  Scenario: The GM can't narrate to an area the pack does not have
    Given a docks session with "rowan" claimed
    When the GM says "hello" to the area "nowhere"
    Then that say is refused SCHEMA and nothing was written

  Scenario: A player can't speak as an NPC
    Given a docks session with "rowan" claimed
    When "rowan" says "hello" to the session as "aldric"
    Then that say is refused SCHEMA and nothing was written
