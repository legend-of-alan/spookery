Feature: A timed action ends against its target

  Scenario: A ten-tick verb in the cast file of the actor it targets still finds its rule when it ends
    Given a docks pack where Aldric's cast file holds a ten-tick verb "ask" that lowers the target's rest
    When Rowan asks Aldric and the session plays until the action ends
    Then Aldric's rest is 2

  Scenario Outline: A refused end leaves its cost unpaid and still lets its round commit
    Given a docks pack whose verbs hold a ten-tick verb "haul" that ends with a cost of 1 rest and <refused cost or effect>
    When Rowan hauls with no lamp oil and the session plays until the action ends
    Then the ending round commits with Rowan's haul refused <reason>, Rowan is no longer busy, and spook verify passes
    And Rowan's rest is 3

    Examples:
      | refused cost or effect          | reason       |
      | takes 8 lamp oil from the actor | MISSING_ITEM |
      | 8 lamp oil                      | CANT_AFFORD  |
