Feature: The AI GM plays a turn as a loop

  Scenario: The GM perceives before it acts
    Given a docks session with a claimed PC and the NPC Mira in the shop
    And a scripted model that perceives as Mira, then has Mira say hello, then ends the turn
    When the player says "evening" to the AI GM
    Then the host saw a perceive as Mira before any say
    And the player saw Mira say hello
    When the player then says "thanks"
    Then that observation's tape line "hello" from "npc:mira", heard by "rowan", holds only from, to, recipients and text

  Scenario: An NPC's perceive holds its notes, and every perceive holds the exits and what lies and is carried there
    Given a docks session with a claimed PC and the NPC Mira in the shop
    And a scripted model that perceives as Mira and as Rowan, then ends the turn
    When the player says "evening" to the AI GM
    Then the perceive as Mira holds the cast's prose and Mira's note "Sweep the floor before closing." to "mira", with no area
    And the perceive as Rowan holds the cast's prose but no notes
    And the perceive as Rowan holds the exits "docks_shop.docks_street to docks_street, stairs to mira_rooms locked"
    And the perceive as Rowan holds "lamp_oil 4" lying in the area and carries nothing

  Scenario: A perceive of one area holds who and what is there, a perceive of the world holds every area and the world's meters, and each holds the exits, each key explained
    Given a docks session with a claimed PC, the NPC Mira in the shop, Aldric on a tile two high, and a shown and a hidden meter on the shop and on the world
    And a scripted model that perceives the shop and the world, then ends the turn
    When the player says "evening" to the AI GM
    Then the perceive of the shop holds exactly "actors, area, area_description, area_items, cast, exits, meters"
    And the perceive of the shop holds the actors "aldric [4,1,2] s, mira [2,0,0] s, rowan [2,0,0] s" with the cast's prose
    And the perceive of the shop holds "lamp_oil 4" lying in the area and the meter "comfort 2"
    And the perceive of the shop holds the exits "docks_shop.docks_street to docks_street, stairs to mira_rooms locked"
    And the perceive of the world holds exactly "areas, kind, world_meters"
    And the perceive of the world holds the world meter "omen 1" and exactly these areas:
      | area         | name         | exits                                                                                                                                       |
      | docks_shop   | Docks Shop   | docks_shop.docks_street to docks_street, stairs to mira_rooms locked                                                                        |
      | docks_street | Docks Street | docks_street.docks_shop to docks_shop, docks_street.gate_yard to gate_yard                                                                  |
      | gate_yard    | Gate Yard    | gate_yard.mill_lane to mill_lane locked, gate_yard.loft to loft, gate_yard.wheel_shed to wheel_shed, gate_yard.docks_street to docks_street |
      | loft         | Loft         | loft.gate_yard to gate_yard                                                                                                                 |
      | mill_lane    | Mill Lane    | mill_lane.gate_yard to gate_yard                                                                                                            |
      | mira_rooms   | Mira's Rooms | stairs to docks_shop locked                                                                                                                 |
      | wheel_shed   | Wheel Shed   | wheel_shed.gate_yard to gate_yard                                                                                                           |
    And each tool's description names each key of its result

  Scenario: A perceive of an area holds the first 800 characters of its gm_notes, and one as an actor there or of an area without them holds none
    Given a docks session with a claimed PC, the NPC Mira in the shop, the shop's gm_notes "The oil on the shelf is watered." and the loft's of 801 characters
    And a scripted model that perceives the shop, the street, the loft and as Mira, then ends the turn
    When the player says "evening" to the AI GM
    Then the perceive of the shop holds the gm_notes "The oil on the shelf is watered."
    And the perceive of the loft holds the first 800 characters of its gm_notes
    And the perceive of the street holds exactly "actors, area, area_description, area_items, cast, exits"
    And the perceive as Mira holds no gm_notes
    And the player was sent a view and no gm_notes
    And each tool's description names each key of its result

  Scenario: The model reads the world time, where every actor is, each queued verb's target and who heard each line, in only the fields it needs, each one explained
    Given a docks session with Harbormouse claimed beside Briar
    When the player says "evening" to the AI GM
    And the model's next turn perceives as Harbormouse, has Briar answer, and queues Briar's strike on Harbormouse, then ends the turn, noting the world time
    And the player queues "ask briar" for the AI GM
    Then that observation holds exactly "actors, cause, menu, new_player_lines, queued_verbs, tape_lines, waiting_on, world_time"
    And that observation's actors are at "aldric docks_shop, bram docks_street, briar gate_yard, harbormouse gate_yard, mira mira_rooms, rowan docks_shop, wren docks_street"
    And that observation shows the world time before the round
    And that observation's queued verbs hold "harbormouse ask briar"
    And that observation's tape line "evening" from "player:harbormouse", heard by "harbormouse", holds only from, to, recipients and text
    And the model's tool results hold exactly these keys:
      | tool     | keys                                                                                                   |
      | perceive | actors, area, area_description, area_items, cast, exits, habits, items_carried, meters, position, rotation, viewer |
      | say      | from, kind, recipients, text, to                                                                       |
      | queue    | actor, kind, target, verb                                                                              |
      | end_turn | changed_keys, dice, kind, rolls, show_effects                                                          |
    And the end_turn result changes no act count
    And the system message names each key of that observation
    And each tool's description names each key of its result
    And the model's queue parameters are "actor, target, verb"

  Scenario: The GM still reads text a rule showed two rounds ago, which recent_commits does not repeat
    Given a docks session with Harbormouse claimed beside Briar
    When the player says "evening" to the AI GM
    And Harbormouse queues "ask briar" for the AI GM and says "wait for me" while the model's turn runs
    And the player says "first", then queues "wait", and the round commits
    And the player says "second", then queues "wait", and the round commits
    And the player then says "later"
    Then that observation's recent_commits hold 3 commits
    And that observation's recent_commits hold no show_effects
    And the system message names each key of that observation
    And that observation's tape lines read:
      | from               | text               | recipients  |
      | player:harbormouse | evening            | harbormouse |
      | player:harbormouse | wait for me        | harbormouse |
      | rules              | Briar steps aside. | harbormouse |
      | player:harbormouse | first              | harbormouse |
      | player:harbormouse | second             | harbormouse |

  Scenario: The GM recovers after a refusal
    Given a docks session with a claimed PC and the NPC Mira in the shop
    And a scripted model that queues a verb Mira can't play
    When the host refuses the queue
    Then the model's next call carries the refusal "UNKNOWN_VERB" as the tool result
    And the scripted model queues wait for Mira and ends the turn
    And one round is committed

  Scenario: The GM runs several NPCs in one round
    Given a docks session with a claimed PC and the NPCs Mira and Aldric in the shop
    And a scripted model that queues a verb for Mira and a verb for Aldric, then ends the turn
    When the player queues travel
    Then the round resolves the player's, Mira's and Aldric's verbs together
    And the player sees the GM narrate the result, not the dice

  Scenario: The model call limit commits for a stuck model
    Given a docks session with a claimed PC who has queued a verb
    And a scripted model that only ever calls perceive
    When the GM's turn runs
    Then the client commits the round itself
    And the GM reports that the model call limit stopped its turn after 20 calls

  Scenario: A quiet session outlasts the GM turn's step timeout, and the player hears the GM answer the say
    Given a docks session with a claimed PC and the AI GM connected
    And a scripted model that says "welcome" to the session
    When the session stays quiet for longer than the GM turn's step timeout
    And the player says "evening" to the AI GM
    Then the tape contains the text "welcome"
    And the AI GM is still connected

  Scenario: Every model call carries the pack's gm_brief
    Given a docks session with a claimed PC, the NPC Mira in the shop, and gm_brief "Keep it grim."
    And a scripted model that perceives as Mira, then has Mira say hello, then ends the turn
    When the player says "evening" to the AI GM
    Then every model call carries the pack's gm_brief "Keep it grim."

  Scenario: The GM reads what its own commit showed in the end_turn result, and recent_commits holds that commit without its show_effects
    Given a docks session with Harbormouse claimed beside Briar
    And a scripted model that ends the turn, then says the roll lands
    When the player queues "ask briar" for the AI GM
    Then the end_turn result shows "Briar steps aside." to "harbormouse"
    When the player then says "thanks"
    Then that observation's recent_commits hold 1 commit
    And that observation's recent_commits hold no show_effects

  Scenario: The model reads its newest 8 commits, oldest first
    Given a docks session with Harbormouse claimed beside Briar
    And a scripted model that queues Briar's strike on Harbormouse and commits, 9 times in one turn
    When the player says "evening" to the AI GM
    And the player then says "thanks"
    Then that observation's recent_commits are the last 8 of the 9 end_turn results, oldest first

  Scenario: The GM reads a turn-end commit in the narration turn the commit starts and in the turn after
    Given a docks session with Harbormouse claimed beside Briar
    And a scripted model that queues Briar's strike on Harbormouse and answers with no tool call
    When the player queues "travel wheel_shed" for the AI GM
    Then one round is committed
    When the commit starts a narration turn
    Then that observation's newest commit refuses "briar strike NOT_IN_SPEC"
    When the player then says "thanks"
    Then that observation's newest commit refuses "briar strike NOT_IN_SPEC"

  Scenario: A player who can act and has not queued keeps the round open, and the GM's own queue starts no turn
    Given a docks session with Harbormouse and Rowan claimed
    And a scripted model that queues Briar's wait and answers with no tool call
    When Harbormouse queues "ask briar" for the AI GM
    And Rowan queues "wait" for the AI GM
    Then one round plays Harbormouse's, Briar's and Rowan's verbs together
    And the model's turns were caused by "queued_verb, queued_verb, commit"

  Scenario: end_turn commits with a player still to act, whom the observation names
    Given a docks session with Harbormouse and Rowan claimed
    And a scripted model that ends the turn
    When Harbormouse queues "ask briar" for the AI GM
    Then one round is committed
    And the first observation waits on "rowan"

  Scenario: A player who releases wakes the check, and the commit starts a narration turn
    Given a docks session with Harbormouse and Rowan claimed
    When Harbormouse queues "ask briar" for the AI GM
    And Rowan releases the claim
    Then one round is committed
    When the commit starts a narration turn
    Then that observation's newest commit changes "world_flag passage"

  Scenario: With no PC claimed, the NPC verbs the GM queued wait for a player
    Given a docks session with Harbormouse claimed beside Briar
    And a scripted model that queues Briar's wait and answers with no tool call
    When the player says "evening" to the AI GM
    And Harbormouse releases the claim
    And Rowan claims and says "hello"
    Then no turn before that observation narrated a commit
    And round index is 0
    And that observation's queued verbs hold "briar wait"

  Scenario: A model GM that connects while every PC is travelling plays the travel to its end, and reads where the PC is before each turn
    Given a docks session with Rowan claimed on a three-round travel to Mira's rooms, one round per fast-forward
    When the AI GM connects
    Then Rowan arrives in Mira's rooms with no player input
    When the player then says "home"
    Then the model narrated 3 commits, each in a turn of its own
    And those turns read Rowan at "docks_shop, docks_shop, mira_rooms"

  Scenario: A turn that called end_turn does not commit again at its end
    Given a docks session with Rowan claimed where a travel takes two rounds, one round per fast-forward
    And a scripted model that ends the turn
    When the player queues "travel docks_shop.docks_street" for the AI GM
    And the player then says "thanks"
    Then that observation's recent_commits hold 1 commit
    And no turn before that observation narrated a commit
