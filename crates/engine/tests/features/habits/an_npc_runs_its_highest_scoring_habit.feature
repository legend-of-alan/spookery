Feature: An NPC runs its highest scoring habit

  Scenario Outline: The habit whose factors add up highest runs, and a factor whose condition fails adds nothing
    Given Mira's habits are "sweep" with the factors "<sweep>" and "polish" with the factors "<polish>"
    When a round runs with Rowan beside Mira
    Then Mira ran "<ran>"

    Examples:
      | sweep                   | polish                                                                  | ran    |
      | { weight: 1 }           | { weight: 1 }, { weight: 2 }                                            | polish |
      | { weight: 3 }           | { weight: 1 }, { weight: 1 }                                            | sweep  |
      |                         | { weight: -1 }                                                          | sweep  |
      | { weight: 1 }           | { weight: self.vigor + 1 }                                              | polish |
      | { weight: 1 }           | { weight: 5, if: { players: { op: '>=', value: 1 } } }                  | polish |
      | { weight: 1 }           | { weight: 5, if: { players: { op: '>=', value: 2 } } }                  | sweep  |
      | { weight: 1 }           | { weight: 5, if: [players: { op: '>=', value: 1 }, note_exists: none] } | sweep  |
      | { weight: 1 }           | { weight: 9223372036854775807 }, { weight: 1 }                          | sweep  |

  Scenario: The seed picks between habits that tie, the same one each time
    Given Mira's habits are "sweep" with the factors "{ weight: 1 }" and "polish" with the factors "{ weight: 1 }"
    When a round runs twice from each of 8 seeds
    Then both runs from a seed ran the same habit, the one the round told of as chosen
    And each habit ran from some seed

  Scenario: A verb the GM queued for Mira runs instead of her habit, even a habit that touches a present player, and the habit runs the round after
    Given the docks pack, where Mira's door-note habit is due
    When the GM queues "wait" for Mira with Rowan present and a round runs
    Then Mira's wait lands and she leaves no door note
    When another round runs with Rowan present
    Then the door note is addressed to rowan

  Scenario: A habit the GM queued behind another verb for the same NPC is refused, because the NPC has acted
    Given Mira's habits are "sweep" with the factors "" and "polish" with the factors ""
    When the GM queues "wait, sweep" for Mira with Rowan present and a round runs
    Then the only refusal is "mira INELIGIBLE", and Mira ran no habit

  Scenario Outline: A round tells of an NPC with no habit to run, or a tie, only beside a present player
    Given Mira's habits are "sweep" with the factors "<sweep>" and "polish" with the factors "<polish>"
    And Mira <can> sweep and polish
    When a round runs with <players>
    Then the round tells of the NPC decision "<decision>"

    Examples:
      | sweep         | polish        | can    | players           | decision                                  |
      | { weight: 2 } | { weight: 2 } | can    | Rowan beside Mira | mira docks_shop tie sweep 2 polish 2      |
      | { weight: 2 } | { weight: 1 } | can    | Rowan beside Mira |                                           |
      | { weight: 2 } | { weight: 2 } | cannot | Rowan beside Mira | mira docks_shop no_habit                  |
      | { weight: 2 } | { weight: 2 } | can    | Rowan elsewhere   |                                           |
      | { weight: 2 } | { weight: 2 } | can    | nobody present    |                                           |
      | { weight: 2 } | { weight: 2 } | cannot | nobody present    |                                           |

  Scenario Outline: A round that only ran a habit says so, but not when a modifier also ended in it
    Given Mira's habits are "sweep" with the factors "{ weight: 1 }" and "polish" with the factors ""
    And <modifier>
    When a round runs with Rowan beside Mira
    Then Mira ran "sweep"
    And the round <claim> that habits did all of it

    Examples:
      | modifier                          | claim        |
      | Rowan has no modifier             | says         |
      | Rowan's modifier ends in one tick | does not say |

  Scenario: Idle rounds tell of no NPC decision, even on a tie
    Given Mira's habits are "sweep" with the factors "{ weight: 1 }" and "polish" with the factors "{ weight: 1 }"
    When the idle rounds due after two hours run
    Then the idle rounds tell of no NPC decision
