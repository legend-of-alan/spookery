Feature: Habit factors are checked like conditions

  Scenario Outline: A factor that a score cannot read fails spook check at its line
    Given a docks session
    And Mira's habit has the factor "<factor>"
    When the operator runs spook check
    Then the command exits 1
    And the report names "<phrase>"
    And the report names the line in cast/mira.yaml holding "<line>"

    Examples:
      | factor                                                                  | phrase                                           | line              |
      | weight: 1d4                                                             | a condition, a cost or a factor cannot roll dice | weight: 1d4       |
      | weight: 1, if: { meter: { of: self, id: vigor, op: '>=', value: 1d4 } } | a condition, a cost or a factor cannot roll dice | value: 1d4        |
      | weight: self.nope                                                       | expression reads meter 'nope'                    | weight: self.nope |
      | weight: target.vigor                                                    | says target in a number                          | id: toss          |
      | weight: 1, if: { meter: { of: target, id: vigor, op: '>=', value: 1 } } | target                                           | id: toss          |
      | weight: 1, if: { meter: { of: self, id: nope, op: '>=', value: 1 } }    | rule 'toss' names meter 'nope'                   | id: nope          |

  Scenario Outline: A factor's condition that names what the pack lacks fails spook check
    Given a docks session
    And Mira's habit has the factor "<factor>"
    When the operator runs spook check
    Then the command exits 1
    And the report names "<phrase>"
    And the report names "cast/mira.yaml"

    Examples:
      | factor                                                        | phrase                                             |
      | weight: 1, if: { cycle: { id: tide, from: 1, to: 2 } }        | there is no cycle tide                             |
      | weight: 1, if: { flag: { of: ghost, id: seen, is: true } }    | rule 'toss' names 'ghost', which is not an entity |

  Scenario: Factors on a rule that is not a habit fail spook check at the rule
    Given a docks session
    And the pack's hit has a factor
    When the operator runs spook check
    Then the command exits 1
    And the report names "rule 'hit' has factors but is not a habit"
    And the report names the line holding "id: hit"
