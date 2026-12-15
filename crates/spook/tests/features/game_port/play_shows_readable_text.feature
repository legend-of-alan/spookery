Feature: Play shows readable text

  Scenario: A docks session shows the place and who is present
    Given a docks session
    When play joins the session with --plain
    Then play shows "You are in Docks Shop."
    And play shows "Here: Aldric, You"
    And play shows no protocol JSON

  Scenario: Speech is the speaker and the text
    Given a docks session
    When play joins the session on a free loopback address
    And play says "hello"
    Then play shows "You: hello"
    When play types "say Aldric hi"
    Then play shows "You: hi"
    When play types "tell aldric good evening"
    Then play shows "You: good evening"
    When play types "say place hi there"
    Then play shows "You: hi there"
    And play shows no protocol JSON

  Scenario: A second player is refused in a sentence
    Given a docks session with a claimed PC
    When another play picks rowan on that session
    Then the command exits 1
    And stderr shows "That character is already taken. [PC_TAKEN]"
    And stderr has no protocol JSON
    And stdout shows the picker:
      """
      Choose a character:
      Harbormouse
      Rowan (in use)
      Wren
      """

  Scenario: Raw play shows the claim's view right after claimed
    Given a docks session
    When play joins the session with raw messages
    Then play shows the claim's view right after claimed

  Scenario: A note shows once as a sentence after the claim and in the next round's update
    Given a docks session
    When thirteen rounds pass
    And play joins the session on a free loopback address
    Then play shows the door note once as a sentence
    And play shows no protocol JSON
    When play types "wait"
    Then the round's update shows the door note only under Notes

  Scenario: Rejoining shows earlier speech under one heading
    Given a docks session
    When play joins the session on a free loopback address
    And play says "hello Briar"
    Then play shows "You: hello Briar"
    When play joins the session on a free loopback address
    Then play shows earlier speech under one heading

  Scenario: A strike keeps the target's health off the player's line
    Given a docks session where harbormouse's might is 40
    When play joins the session as "harbormouse"
    And play types "strike Briar"
    And play says "done"
    Then play shows "You: done"
    And play shows "Your roll succeeded."
    And play does not show "Health is now"

  Scenario Outline: A used item shows as used up, and the meter reads by its name or its id
    Given <session>
    When play joins the session as "harbormouse"
    And play types "use Bitter tonic"
    Then play shows "Your Bitter tonic was used up. Your <meter> is now 12."

    Examples:
      | session                              | meter  |
      | a docks session                      | Health |
      | a docks session where hp has no name | Hp     |

  Scenario: An unseen gain does not turn a use into a move
    Given a docks session where a sip costs harbormouse a tonic and gives Bram one
    When play joins the session as "harbormouse"
    And play types "sip"
    Then play shows "Your Bitter tonic was used up."
    And play does not show "gained"
    And play does not show "Bram"

  Scenario: An item gained and given back in one action is no change
    Given a docks session where a juggle gains harbormouse a tonic and gives it back
    When play joins the session as "harbormouse"
    And play types "juggle"
    And play says "done"
    Then play shows "You: done"
    And play does not show "Bitter tonic was"

  Scenario: Dropping an item is a move
    Given a docks session
    When play joins the session as "harbormouse"
    And play types "drop Bitter tonic"
    Then play shows "You dropped the Bitter tonic."

  Scenario: A move to another place shows the place's name
    Given a docks session
    When play joins the session as "harbormouse"
    And play types "travel Loft"
    Then play shows "Your place is now Loft."

  Scenario: Changes the player may not know stay hidden
    Given a docks session where a spill leaves Briar a note and costs Briar 1 hp
    When play joins the session as "harbormouse"
    And play types "spill"
    And play says "done"
    Then play shows "You: done"
    And play does not show "Briar's hp"
    And play does not show "the sealed name"

  Scenario: A round does not reprint a room that did not change
    Given a docks session
    When play joins the session as "harbormouse"
    And play types "use Bitter tonic"
    And play says "done"
    Then play shows "You: done"
    And play shows "Your Bitter tonic was used up. Your Health is now 12."
    And play shows "You are in Gate Yard." 1 time
    When play types "look"
    Then play shows "You are in Gate Yard." 2 times
    When play types "travel Loft"
    And play says "there"
    Then play shows "You: there"
    And play shows "You are in Loft." 1 time

  Scenario: A timed action reprints the room once
    Given a docks session where a chant takes 20 ticks
    When play joins the session as "harbormouse"
    And another player holds rowan
    And play types "chant"
    Then play shows "chanting until tick" 1 time
    When rowan waits
    And play says "awake"
    Then play shows "You: awake"
    And play shows "chanting until tick" 1 time
