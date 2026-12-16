Feature: The AI GM plays a turn as a loop

  Scenario: The GM perceives before it acts
    Given a docks session with a claimed PC and the NPC Mira in the shop
    And a scripted model that perceives as Mira, then has Mira say hello, then ends the turn
    When the player says "evening" in the shop
    Then the host saw a perceive as Mira before any say
    And the player saw Mira say hello
    When the player says "thanks" in the shop
    Then the model's next call shows Mira's "hello" from npc:mira

  Scenario: An NPC's perceive holds its notes and a player's holds only who is here
    Given a docks session with a claimed PC and the NPC Mira in the shop
    And a scripted model that perceives as Mira and as Rowan, then ends the turn
    When the player says "evening" in the shop
    Then the perceive as Mira holds the cast's prose and Mira's notes
    And the perceive as Rowan holds the cast's prose but no notes

  Scenario: The GM recovers after a refusal
    Given a docks session with a claimed PC and the NPC Mira in the shop
    And a scripted model that queues a verb Mira can't play
    When the host refuses the queue
    Then the model's next call carries the refusal as the tool result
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

  Scenario: A quiet session outlasts the graph's task timeout
    Given a docks session with a claimed PC and the AI GM connected
    When the session stays quiet for longer than the graph's task timeout
    And the player says "evening" in the shop
    Then the scripted model is called for that say
    And the AI GM is still connected

  Scenario: Every model call carries the pack's gm_notes
    Given a docks session with a claimed PC, the NPC Mira in the shop, and gm_notes "Keep it grim."
    And a scripted model that perceives as Mira, then has Mira say hello, then ends the turn
    When the player says "evening" in the shop
    Then every model call carries the pack's gm_notes "Keep it grim."

  Scenario: The GM reads what its own commit showed once, in the end_turn result
    Given a docks session with Harbormouse claimed beside Briar
    And a scripted model that ends the turn, then says the roll lands
    When the player queues "ask briar" for the AI GM
    Then the end_turn result shows "Briar steps aside." to "harbormouse"
    When the player then says "thanks"
    Then that observation holds no last_commit

  Scenario: The GM reads a turn-end commit once, in the narration turn the commit starts
    Given a docks session with Harbormouse claimed beside Briar
    And a scripted model that queues Briar's strike on Harbormouse and answers with no tool call
    When the player queues "travel wheel_shed" for the AI GM
    Then one round is committed
    When the commit starts a narration turn
    Then that observation's last_commit refuses "briar strike NOT_IN_SPEC"
    When the player then says "thanks"
    Then that observation holds no last_commit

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
    Then that observation's last_commit changes "actor_last_act_round harbormouse"

  Scenario: With no PC claimed, the NPC verbs the GM queued wait for a player
    Given a docks session with Harbormouse claimed beside Briar
    And a scripted model that queues Briar's wait and answers with no tool call
    When the player says "evening" in the shop
    And Harbormouse releases the claim
    And Rowan claims and says "hello"
    Then no turn before that observation narrated a commit
    And round index is 0
    And that observation's queued verbs hold "briar wait"

  Scenario: A model GM that connects while every PC is walking plays the walk to its end
    Given a docks session with Rowan claimed on a three-round walk to Mira's rooms, one round per fast-forward
    When the AI GM connects
    Then Rowan arrives in Mira's rooms with no player input
    When the player then says "home"
    Then the model narrated 3 commits, each in a turn of its own

  Scenario: A turn that called end_turn does not commit again at its end
    Given a docks session with Rowan claimed beside a two-round walk to the street, one round per fast-forward
    And a scripted model that ends the turn
    When the player queues "travel docks_shop.docks_street" for the AI GM
    And the player then says "thanks"
    Then that observation holds no last_commit
    And no turn before that observation narrated a commit
