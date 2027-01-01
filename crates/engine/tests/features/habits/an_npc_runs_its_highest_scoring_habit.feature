Feature: An NPC runs its highest scoring habit

  Scenario Outline: The habit whose factors add up highest runs, and a factor whose condition fails adds nothing, and a habit whose score cannot be read is skipped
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

  Scenario Outline: The GM's verb runs instead of Mira's habit, and a hold keeps her from it until the GM releases her, across a reload and in verification
    Given the docks pack, where Mira's door-note habit is due
    When the GM queues "<first>" for Mira, then "<second>" after <rounds> rounds, with a reload after the first, and rounds run with <players> until she leaves her door note
    Then she <acted> in round 1
    And she leaves the note in round <round>
    And no verb was refused
    And spook verify passes and re-derives every roll

    Examples:
      | first         | second           | rounds | players        | acted       | round |
      | wait          |                  | 1      | Rowan present  | acted       | 2     |
      | wait and hold | release          | 3      | Rowan present  | acted       | 4     |
      | hold          | release          | 3      | Rowan present  | did not act | 4     |
      | hold          | release          | 3      | nobody present | did not act | 4     |
      | hold          | wait and release | 3      | Rowan present  | did not act | 5     |
      | hold, wait    | release          | 3      | Rowan present  | acted       | 4     |
      | hold, release |                  | 1      | Rowan present  | acted       | 1     |
      | release, hold | release          | 2      | Rowan present  | did not act | 3     |

  Scenario: A habit the GM queued behind another verb for the same NPC is refused, because the NPC has acted, and the hold sent with it still applies
    Given Mira's habits are "sweep" with the factors "" and "polish" with the factors ""
    When the GM queues "wait, sweep and hold" for Mira with Rowan present and a round runs
    Then the only refusal is "mira INELIGIBLE"
    When 1 more rounds run with Rowan present
    Then Mira ran ""

  Scenario: A busy NPC's habit ends during a hold and it starts no other, while another NPC keeps to its habits
    Given Mira's habits are "sweep" with the factors "" and "polish" with the factors "{ weight: -1 }"
    And those habits take 3 ticks, and Aldric has them too
    When a round runs with Rowan beside Mira
    And the GM queues "hold" for Mira with Rowan present and a round runs
    And 2 more rounds run with Rowan present
    Then Mira ran "sweep"
    And Mira is free and Aldric is busy

  Scenario Outline: A round says that habits did all of it when nothing else gave the GM something to narrate
    Given Mira's habits are "sweep" with the factors "{ weight: 1 }" and "polish" with the factors ""
    And <setup>
    When the GM queues "<verb>" for <npc> with Rowan beside Mira and a round runs
    Then Mira ran "<ran>"
    And the round <says> that habits did all of it

    Examples:
      | setup                                              | npc    | verb | ran          | says         |
      | a change rule sets "swept" on Mira when she sweeps | briar  |      | sweep, swept | says         |
      | the verb "hail" shows a text to all in its area    | briar  | hail | sweep        | says         |
      | the verb "hail" shows a text to all in its area    | aldric | hail | sweep        | does not say |
      | Rowan's modifier ends in one tick                  | briar  |      | sweep        | does not say |

  Scenario: Idle rounds run the habit that scores highest, and none while the GM holds the NPC
    Given Mira's habits are "sweep" with the factors "" and "polish" with the factors "{ weight: 1 }"
    When the GM queues "hold" for Mira and the idle rounds due after two hours run
    Then Mira ran ""
    When the GM queues "release" for Mira and the idle rounds due after two hours run
    Then Mira ran "polish"
