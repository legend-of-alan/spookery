Feature: Exit locks open once and stay open

  Scenario: The door opens when the key holder arrives and stays open after the key is gone
    Given the stair door in the shop needs brass_key
    When Mira arrives at the shop holding brass_key
    Then after that round the stair door is open
    And the GM sees "path_flag stairs open" and "actor_position mira" change
    And a change rule watching open has run in that round
    When Mira drops brass_key
    Then Mira can still take the stairs
    And the stair door is open from Mira's rooms too

  Scenario: The door opens from Mira's rooms when the key holder waits there
    Given the stair door in the shop needs brass_key, and Mira holds it in her rooms
    When Aldric waits a round
    Then after that round the stair door is open

  Scenario: The door stays locked in a round whose state keys are spent
    Given the stair door in the shop needs brass_key, and Mira holds it in her rooms
    And the pack allows 2 state keys per round, as many as a wait spends
    When Aldric waits a round
    Then after that round the stair door is locked

  Scenario: Another actor walks through an opened door
    Given Mira opened the stair door
    When Aldric, who has no key, takes the stairs
    Then Aldric reaches Mira's rooms

  Scenario: A pack effect locks it again
    Given Mira opened the stair door
    When Aldric bolts the stairs, whose flag effect on its target sets open on path:stairs to false
    Then the GM's travel for Aldric up the stairs is refused NO_EXIT at once
    And it opens again only when someone holding brass_key is in the shop
