Feature: Change rules fire after each action

  Change rules run right after each start and each end lands, so every action's change
  fires its watchers and a rule can react before the next action in the round.
  At most 4 passes run after each action, not 4 in the whole round.

  Background:
    Given a docks session with Rowan, Wren and Harbormouse present in the shop

  Scenario: A door opened twice in one round rings the bell twice
    Given a rule rings the bell whenever the cellar door opens
    When Rowan opens the door, Wren closes it and Harbormouse opens it in the same round
    Then the bell rings twice this round, raising Rowan's vigor by 2

  Scenario: A rule reacts before the next action in the round
    Given a rule locks the gate when Rowan arrives in the street
    When Rowan plays "go_street" and Wren plays "go_gate" in the same round
    Then Wren is refused because the gate is locked

  Scenario: Each action's change rules get their own passes
    Given two chains of 3 change rules, one started by pull and one by push
    When Rowan plays "pull" and Wren plays "push" in the same round
    Then all 6 change rules ran
