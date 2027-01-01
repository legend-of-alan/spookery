Feature: The AI GM plays a turn as a loop

  Scenario: The GM perceives before it acts
    Given a docks session with a claimed PC and the NPC Mira in the shop
    And a scripted model that perceives as Mira, then has Mira say hello
    When the player says "evening" to the AI GM
    Then the host saw a perceive as Mira before any say
    And the player saw Mira say hello
    When the player then says "thanks"
    Then that observation's tape line "hello" from "npc:mira", heard by "rowan", holds only from, to, recipients and text

  Scenario: An NPC's perceive holds its notes, and every perceive holds the exits and what lies and is carried there
    Given a docks session with a claimed PC and the NPC Mira in the shop
    And a scripted model that perceives as Mira and as Rowan
    When the player says "evening" to the AI GM
    Then the perceive as Mira holds the cast's prose and Mira's note "Sweep the floor before closing." to "mira", with no area
    And the perceive as Rowan holds the cast's prose but no notes
    And the perceive as Rowan holds the exits "docks_shop.docks_street to docks_street, stairs to mira_rooms locked"
    And the perceive as Rowan holds "lamp_oil 4" lying in the area and carries nothing

  Scenario: A perceive of one area holds who and what is there, a perceive of the world holds every area and the world's meters, and each holds the exits, each key explained
    Given a docks session with a claimed PC, the NPC Mira in the shop, Aldric on a tile two high, and a shown and a hidden meter on the shop and on the world
    And a scripted model that perceives the shop and the world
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
    And a scripted model that perceives the shop, the street, the loft and as Mira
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
    And the model's next turn perceives as Harbormouse, has Briar answer, and queues Briar's strike on Harbormouse, noting the world time
    And the player queues "ask briar" for the AI GM
    And the player says "well" to the AI GM
    Then that observation holds exactly "actors, cause, menu, new_player_lines, queued_verbs, tape_lines, world_time"
    And that observation's actors are at "aldric docks_shop, bram docks_street, briar gate_yard, harbormouse gate_yard, mira mira_rooms, rowan docks_shop, wren docks_street"
    And that observation shows the noted world time
    And that observation's queued verbs hold "harbormouse ask briar"
    And that observation's tape line "evening" from "player:harbormouse", heard by "harbormouse", holds only from, to, recipients and text
    And the model's tool results hold exactly these keys:
      | tool     | keys                                                                                                   |
      | perceive | actors, area, area_description, area_items, cast, exits, habits, items_carried, meters, position, rotation, viewer |
      | say      | from, kind, recipients, text, to                                                                       |
      | queue    | actor, kind, target, verb                                                                              |
    And the system message names each key of that observation
    And each tool's description names each key of its result
    And the model's queue parameters are "actor, hold, target, verb"
    When the next heartbeat runs a round
    And the round starts a narration turn
    Then that observation's newest round holds exactly "changed_keys, dice, is_new, player_verbs, rolls, world_time"
    And that observation's newest round ran the player verbs "harbormouse ask"
    And that observation's queued verbs hold ""
    And that observation's newest round changes no act count
    And the system message names each key of that observation

  Scenario: The GM still reads text a rule showed two rounds ago, which recent_rounds does not repeat
    Given a docks session with Harbormouse claimed beside Briar
    When the player says "evening" to the AI GM
    And the player queues "ask briar" for the AI GM
    And the next heartbeat runs a round
    And the round starts a narration turn
    And the player then says "first"
    And the player queues "exert" for the AI GM
    And the next heartbeat runs a round
    And the round starts a narration turn
    And the player then says "later"
    Then that observation's recent_rounds hold 2 rounds and no show_effects
    And the system message names each key of that observation
    And that observation's tape lines read:
      | from               | text               | recipients  |
      | player:harbormouse | evening            | harbormouse |
      | rules              | Briar steps aside. | harbormouse |
      | player:harbormouse | first              | harbormouse |

  Scenario: A turn starts one second after the player speaks and shows all that happened in that second
    Given a docks session with a claimed PC and the AI GM connected
    When the player says "evening", then queues "travel docks_street", and a heartbeat runs it
    And 900 ms pass for the AI GM
    Then the model has not been called
    When rowan says "goodbye"
    And 100 ms pass for the AI GM
    And the model reads "goodbye" with no more time passing for the AI GM
    Then that observation's newest round ran the player verbs "rowan travel"
    And that observation's newest round is new to the model
    When the player then says "thanks"
    Then the model's turns were caused by "speech, speech"

  Scenario: What players say and do while the model answers starts one more turn, as soon as the model is done
    Given a docks session with Harbormouse claimed beside Briar
    When the player says "evening" and the model takes a while to answer
    And the player says "wait for me", then queues "ask briar", and a heartbeat runs it
    And the model answers
    And the model reads "wait for me" with no more time passing for the AI GM
    Then that observation's newest round ran the player verbs "harbormouse ask"
    When the player then says "thanks"
    Then the model's turns were caused by "speech, speech, speech"

  Scenario: The GM takes no turn for a round where actors only wait or step within an area and its own hold starts, and never reads it
    Given a docks session with a claimed PC and the NPC Mira in the shop
    And a scripted model that has Mira step to "3,0" and holds Aldric
    When the player says "evening" to the AI GM
    Then the model read that Aldric's hold is queued
    When a heartbeat runs the player's "move 1,0"
    Then Mira has stepped to "3,0"
    When a heartbeat runs the player's "wait"
    And 1000 ms pass for the AI GM
    And the player then says "thanks"
    Then that observation holds exactly "actors, cause, menu, new_player_lines, queued_verbs, tape_lines, world_time"
    And that observation shows only aldric held
    And the model's turns were caused by "speech, speech"

  Scenario: The GM takes no turn for a round that only NPCs acted in, and reads it in its next turn
    Given a docks session with Harbormouse claimed beside Briar
    And a scripted model that queues Briar's strike on Harbormouse and answers with no tool call
    When the player says "evening" to the AI GM
    And the next heartbeat runs a round
    And 1000 ms pass for the AI GM
    And the player then says "thanks"
    Then that observation's newest round is new to the model
    And the model's turns were caused by "speech, speech"

  Scenario: The GM narrates a round where the player only waited and an NPC struck them
    Given a docks session with Harbormouse claimed beside Briar
    And a scripted model that queues Briar's strike on Harbormouse and answers with no tool call
    When the player says "evening" to the AI GM
    And the player queues "wait" for the AI GM
    And the next heartbeat runs a round
    And the round starts a narration turn
    Then that observation's newest round ran the player verbs "harbormouse wait"
    And that observation's newest round is new to the model
    And the model's turns were caused by "speech, round"

  Scenario Outline: A player's wait beside NPCs on routine habits starts no turn, and a real verb does
    Given a claimed PC beside Mira and Aldric, whose restock habits tie, and the AI GM connected
    When a heartbeat runs the player's "<verb>"
    And 1000 ms pass for the AI GM
    And the player then says "thanks"
    Then the model's turns were caused by "<causes>"
    And that observation's newest round changes "area_floor_item docks_shop lamp_oil 2,0"

    Examples:
      | verb  | causes        |
      | wait  | speech        |
      | exert | round, speech |

  Scenario: The round the GM has to narrate outlasts 8 newer rounds where the player only waited beside working NPCs
    Given a claimed PC beside Mira and Aldric, whose restock habits tie and take 2 ticks, and the AI GM connected
    When the player says "evening" and the model takes a while to answer
    And a heartbeat runs the player's "exert"
    And the player waits in 8 rounds
    And the model answers
    And the player then says "thanks"
    Then that observation's recent_rounds hold 8 rounds and no show_effects
    And that observation's oldest round ran the player verbs "rowan exert"

  Scenario Outline: A round where habits end starts a turn only when a player's own action ends in it too
    Given a claimed PC beside Mira and Aldric, whose restock habits tie and take 2 ticks, and the AI GM connected
    When a heartbeat runs the player's "<verb>"
    And 1000 ms pass for the AI GM
    And <next>
    And 1000 ms pass for the AI GM
    And the player then says "thanks"
    Then the model's turns were caused by "<causes>"

    Examples:
      | verb | next                                 | causes               |
      | wait | a heartbeat runs the player's "wait" | speech               |
      | doze | the next heartbeat runs a round      | round, round, speech |

  Scenario: The GM narrates a round that only refused a player's verb
    Given a docks session with a claimed PC and the AI GM connected
    When a heartbeat runs the player's "move 1,0"
    And the player queues "take lamp_oil" for the AI GM
    And the next heartbeat runs a round
    And the round starts a narration turn
    Then that observation's newest round refuses "rowan take MISSING_ITEM"

  Scenario: The GM recovers after a refusal
    Given a docks session with a claimed PC and the NPC Mira in the shop
    And a scripted model that queues a verb Mira can't play
    When the host refuses the queue
    Then the model's next call carries the refusal "UNKNOWN_VERB" as the tool result
    And the scripted model queues wait for Mira
    When the next heartbeat runs a round
    Then that round played the verbs of "Mira"
    When the player then says "thanks"
    Then the model's turns were caused by "speech, speech"

  Scenario: The GM runs several NPCs in one round, holds one of them, narrates the round, and reads the hold until it releases the NPC
    Given a docks session with a claimed PC and the NPCs Mira and Aldric in the shop
    And a scripted model that queues a verb for Mira with a hold and a verb for Aldric
    When the player says "evening" to the AI GM
    And the player queues travel
    And the model's next turn narrates
    And the next heartbeat runs a round
    Then that round played the verbs of "Rowan, Mira, Aldric"
    And the player sees the GM narrate the result, not the dice
    When the model's next turn releases Mira
    And the player says "thanks" to the AI GM
    Then that observation shows only mira held
    And the system message names each key of that observation
    When the next heartbeat runs a round
    And the player then says "goodbye"
    Then that observation shows nobody held

  Scenario: The model call limit stops a stuck model's turn
    Given a docks session with a claimed PC and the AI GM connected
    And a scripted model that only ever calls perceive
    When the player says "evening" to the AI GM
    Then the GM reports that the model call limit stopped its turn after 20 calls
    And the AI GM is still connected

  Scenario: A quiet session outlasts the GM turn's step timeout, and the player hears the GM answer the say
    Given a docks session with a claimed PC and the AI GM connected
    And a scripted model that says "welcome" to the session
    When the session stays quiet for longer than the GM turn's step timeout
    And the player says "evening" to the AI GM
    Then the tape contains the text "welcome"
    And the AI GM is still connected

  Scenario: Every model call carries the pack's gm_brief
    Given a docks session with a claimed PC, the NPC Mira in the shop, and gm_brief "Keep it grim."
    And a scripted model that perceives as Mira, then has Mira say hello
    When the player says "evening" to the AI GM
    Then every model call carries the pack's gm_brief "Keep it grim."

  Scenario: The model reads its newest 8 rounds, oldest first
    Given a docks session with Harbormouse claimed beside Briar
    When the player says "evening" to the AI GM
    And the player exerts in 9 rounds
    And the player then says "thanks"
    Then that observation's recent_rounds are the last 8 rounds, oldest first

  Scenario: The GM reads what a round refused in the narration turn the round starts and in the turn after
    Given a docks session with Harbormouse claimed beside Briar
    And a scripted model that queues Briar's strike on Harbormouse and answers with no tool call
    When the player queues "travel wheel_shed" for the AI GM
    And the player says "evening" to the AI GM
    And the next heartbeat runs a round
    And the round starts a narration turn
    Then that observation's newest round refuses "briar strike NOT_IN_SPEC"
    And that observation's newest round is new to the model
    When the player then says "thanks"
    Then that observation's newest round refuses "briar strike NOT_IN_SPEC"
    And that observation's newest round is known to the model

  Scenario: One round runs what two players and the GM queued, and starts the only turn after their queueing
    Given a docks session with Harbormouse and Rowan claimed
    And a scripted model that queues Briar's wait and answers with no tool call
    When the player says "evening" to the AI GM
    And Harbormouse queues "ask briar" for the AI GM
    And Rowan queues "wait" for the AI GM
    And the next heartbeat runs a round
    Then that round played the verbs of "Harbormouse, Briar, Rowan"
    When the round starts a narration turn
    Then the model's turns were caused by "speech, round"
    And that observation's newest round changes "world_flag passage"

  Scenario: A travel that takes two rounds is narrated when it starts and when it ends
    Given a docks session with Rowan claimed where a travel takes two rounds
    When the player queues "travel docks_shop.docks_street" for the AI GM
    And the next heartbeat runs a round
    And the round starts a narration turn
    Then that observation's newest round ran the player verbs "rowan travel"
    And that observation puts rowan in docks_shop
    When the next heartbeat runs a round
    And the round starts a narration turn
    Then that observation's newest round ran the player verbs "rowan travel"
    And that observation puts rowan in docks_street
