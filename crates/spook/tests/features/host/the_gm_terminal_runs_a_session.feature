Feature: The GM terminal runs a session

  Scenario: The GM hears a player, answers, and commits an NPC habit
    Given a docks session
    When play and a human GM share a free loopback port
    And the player says hello to the GM
    Then the GM shows "Rowan: hello"
    And the GM shows no protocol JSON
    When the GM says "good evening"
    Then play shows "GM: good evening"
    When the GM queues Mira's door note and commits
    Then world time advanced one live tick
    And the GM shows "world_note note_mira_door"

  Scenario: The GM speaks as an NPC where it stands
    Given a docks session
    When play and a human GM share a free loopback port
    And the GM types "say as aldric Mind the counter."
    Then play shows "Aldric: Mind the counter."
    And the tape line is said to the place "docks_shop"

  Scenario: Two players queue and one commit empties the queue
    Given a docks session
    When two players and a human GM share a free loopback port
    And each player queues a wait
    Then the GM shows "Rowan queued: wait"
    And the GM shows "Wren queued: wait"
    When the GM commits the queue
    Then world time advanced one live tick
    When the GM types "status"
    Then the GM shows "Queue: empty"

  Scenario: Each commit's roll shows once
    Given a docks session
    When play and a human GM share a free loopback port
    And the GM queues Wren's exert and commits
    And the GM queues Wren's exert and commits
    Then the GM shows 2 rolls

  Scenario: Raw messages are JSON lines
    Given a docks session
    When a human GM connects with raw messages on a free loopback port
    Then the GM shows protocol JSON

  Scenario: The GM's perceive of a place holds its gm_notes, cut at 800 characters, and play never shows them
    Given a docks session where the shop's gm_notes are "The oil on the shelf is watered." and the street's run to 801 characters
    When play and a human GM share a free loopback port, both with raw messages
    And the GM types 'perceive {"scope": {"place": "docks_shop"}}'
    And the GM types 'perceive {"scope": {"place": "docks_street"}}'
    And the GM types 'perceive {"scope": {"place": "mira_rooms"}}'
    Then the GM's perceive of the shop holds the gm_notes "The oil on the shelf is watered."
    And the GM's perceive of the street holds gm_notes cut at 800 characters
    And the GM's perceive of Mira's Rooms holds no gm_notes
    When play types "look"
    And play types "map"
    And play says "done"
    Then play shows '"kind":"map"'
    And play shows '"text":"done"'
    And play does not show "gm_notes"
    And play does not show "The oil on the shelf is watered."

  Scenario: A readable GM perceive of a place shows its gm_notes under its prose
    Given a docks session where the shop's gm_notes are "The oil on the shelf is watered." and the street's run to 801 characters
    When a human GM connects on a free loopback port
    And the GM types 'perceive {"scope": {"place": "docks_shop"}}'
    Then the GM shows each of these blocks:
      """
      Docks Shop

      The shop faces the water. Tins sit in a row. Oil is on the shelf.

      GM notes:
      The oil on the shelf is watered.

      Here: Aldric, Rowan
      """

  Scenario: A second GM is told the GM role is taken
    Given a docks session
    When a human GM connects on a free loopback port
    And another GM tries to claim the GM role
    Then the command exits 1
    And stderr shows "The GM role is already taken. [GM_TAKEN]"

  Scenario: spook gm comes back after the host drops its connection
    Given a docks session
    When a human GM connects on a free loopback port
    And the GM says a line over the message cap
    Then the GM shows "Queue: empty"
    And the GM answers a status it types

  Scenario: spook gm says when older messages it missed were dropped
    Given a docks session served in this process with spook gm behind a proxy that can drop, and rowan claimed
    When the GM client's connection drops while the proxy holds new connections
    And rowan says 300 lines
    And the proxy lets the GM client connect again
    Then the GM shows "Older missed messages were dropped."
    And the GM shows "line 300"
    And the GM shows "Older missed messages were dropped." before "line 45"

  Scenario: An unknown verb is refused in a sentence
    Given a docks session
    When a human GM connects on a free loopback port
    And the GM queues an unknown verb
    Then the GM's stderr shows "That is not a verb. [UNKNOWN_VERB]"

  Scenario: spook gm exits when spook run stops
    Given a docks session
    When a human GM connects on a free loopback port
    And spook run stops
    Then the GM exits

  Scenario: The GM's status names who is in the session and the queue
    Given a docks session
    When play and a human GM share a free loopback port
    And the GM types "status"
    Then the GM shows each of these blocks:
      """
      Claimed PCs: Rowan
      Queue: empty
      """

  Scenario: The GM perceives as an actor and sees no ids or habits
    Given a docks session
    When a human GM connects on a free loopback port
    And the GM types "perceive mira"
    Then the GM shows each of these blocks:
      """
      You are in Mira's Rooms.

      Notes:
      Sweep the floor before closing.

      Meters:
      Health: 8/16
      """
    And the GM does not show "The shop faces the water."
    And the GM does not show "leave_door_note"
    And the GM does not show "mira_rooms"
    And the GM does not show "note_"

  Scenario: A perceive of a place shows its prose, who and what is there, its shown meters and its exits, and one of the world shows its shown meters and places with their exits
    Given a docks session with a shown and a hidden meter on the shop and on the world
    When a human GM connects on a free loopback port
    And the GM types 'perceive {"scope": {"place": "docks_shop"}}'
    Then the GM shows each of these blocks:
      """
      Docks Shop

      The shop faces the water. Tins sit in a row. Oil is on the shelf.

      Here: Aldric, Rowan

      Items here:
      Lamp oil: 4

      Meters:
      Comfort: 2/3

      Exits:
      Docks Street
      stairs to Mira's Rooms (locked)
      """
    When the GM types 'perceive {"scope": "world"}'
    Then the GM shows each of these blocks:
      """
      The world:
      Omen: 1/5

      Docks Shop
        Docks Street
        stairs to Mira's Rooms (locked)

      Mira's Rooms
        stairs to Docks Shop (locked)

      Wheel Shed
        Gate Yard
      """

  Scenario: An unknown GM command points at help
    Given a docks session
    When a human GM connects on a free loopback port
    And the GM types "dance"
    Then the GM's stderr shows "The session does not understand that. Type help."

  Scenario: A GM command with wrong arguments is refused
    Given a docks session
    When a human GM connects on a free loopback port
    And the GM types "perceive a b"
    Then the GM's stderr shows "That line is not valid. [SCHEMA]"
