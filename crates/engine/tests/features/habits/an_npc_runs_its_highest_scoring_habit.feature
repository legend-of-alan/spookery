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
    Then both runs from a seed ran the same habit
    And each habit ran from some seed

  Scenario Outline: A verb the GM queued for Mira runs instead of her habit, even one that touches a present player, and a hold keeps her from it until the hold ends or is released, across a reload and in verification
    Given the docks pack, where Mira's door-note habit is due
    When the GM queues "<first>" for Mira, then "<second>" after a reload, and rounds run with <players> until she leaves her door note
    Then she leaves it in round <round>
    And spook verify passes and re-derives every roll

    Examples:
      | first       | second | players        | round |
      | wait        |        | Rowan present  | 2     |
      | wait hold 1 |        | Rowan present  | 2     |
      | hold 1      |        | Rowan present  | 2     |
      | hold 4      |        | Rowan present  | 5     |
      | hold 0      |        | Rowan present  | 1     |
      | hold 100    | hold 0 | Rowan present  | 2     |
      | hold 100    | hold 3 | Rowan present  | 5     |
      | hold 60     |        | nobody present | 2     |
      | hold 61     |        | nobody present | 3     |

  Scenario: A habit the GM queued behind another verb for the same NPC is refused, because the NPC has acted, and the hold sent with it still applies
    Given Mira's habits are "sweep" with the factors "" and "polish" with the factors ""
    When the GM queues "wait, sweep hold 2" for Mira with Rowan present and a round runs
    Then the only refusal is "mira INELIGIBLE"
    When 1 more rounds run with Rowan present
    Then Mira ran ""

  Scenario: A busy NPC finishes its habit during a hold and starts no other, while another NPC keeps to its habits
    Given Mira's habits are "sweep" with the factors "" and "polish" with the factors "{ weight: -1 }"
    And those habits take 3 ticks, and Aldric has them too
    When a round runs with Rowan beside Mira
    And the GM queues "hold 10" for Mira with Rowan present and a round runs
    And 2 more rounds run with Rowan present
    Then Mira ran "sweep"
    And Mira is free and Aldric is busy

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

  Scenario: Idle rounds run the habit that scores highest
    Given Mira's habits are "sweep" with the factors "" and "polish" with the factors "{ weight: 1 }"
    When the idle rounds due after two hours run
    Then Mira ran "polish"
