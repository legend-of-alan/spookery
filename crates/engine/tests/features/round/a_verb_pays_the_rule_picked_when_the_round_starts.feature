Feature: A verb pays the rule picked when the round starts

  Scenario: A verb pays the cost of the rule picked when the round starts, and its attempt reads the round as the verb lands
    Given a docks pack where the shop's "rummage" costs 1 rest and rolls against the actor's rest, and the shared "rummage" costs 2
    And the walk to the street costs 1 rest
    When Rowan walks to the street and rummages in the same round
    Then Rowan's rest is 1
    And the GM sees Rowan's roll against success_at 1
