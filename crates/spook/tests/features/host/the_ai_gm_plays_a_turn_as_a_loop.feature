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

  Scenario: The GM reads a turn-end commit once, in its next observation
    Given a docks session with Harbormouse claimed beside Briar
    And a scripted model that queues Briar's strike on Harbormouse and answers with no tool call
    When the player queues "travel wheel_shed" for the AI GM
    Then one round is committed
    When the player then says "thanks"
    Then that observation's last_commit refuses "briar strike NOT_IN_SPEC"
    When the player then says "again"
    Then that observation holds no last_commit
