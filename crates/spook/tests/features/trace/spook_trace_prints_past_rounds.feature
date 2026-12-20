Feature: spook trace prints past rounds as text, one event on each line

  Scenario: Trace prints each round's time, intents, effects with their rule, dice and rows, writes nothing, and prints one round alone
    Given a docks session
    And Rowan holds the brass key
    When the operator plays 1 rounds
    And Harbormouse plays "strike briar"
    And Rowan plays "take lamp_oil"
    And Rowan plays "travel stairs"
    And the pack bytes are remembered
    And the operator traces rounds 1 to 9999
    Then the command exits 0
    And stderr shows "rounds 1-4 were traced"
    And every trace line starts with its round, its state_rev and an event word
    And each round's round line gives the state_rev and time its journal line records
    And the trace has these lines, each after its round's prefix
      | round | start                                                         |
      | 1     | effect  cast:mira/leave_door_note {"kind":"note","as":"mira"  |
      | 1     | effect  - {"kind":"flag","intent":"open:stairs"               |
      | 2     | intent  {"id":"                                               |
      | 2     | effect  verb:strike {"kind":"meter","as":"harbormouse"        |
      | 2     | dice    1d20 → 8 = 8 + 30                                     |
      | 2     | entry   meters.briar hp {"base":8,"offset":-3}                |
      | 3     | effect  verb:take {"kind":"item","as":"rowan"                 |
      | 3     | entry   items.place:docks_shop lamp_oil 3                     |
      | 4     | effect  verb:travel {"kind":"move","as":"rowan"               |
    And the pack bytes are unchanged
    When the operator traces round 3
    Then the command exits 0
    And the trace holds rounds 3 to 3

  Scenario: Trace prints the original effects and dice of rounds from before a hotfix, and of rounds whose pack files were edited and not migrated
    Given a docks session
    When Harbormouse plays "strike briar"
    And a rule file changes what strike does
    And the operator runs migrate
    And Harbormouse plays "strike briar"
    And the pack bytes are remembered
    And the operator traces rounds 1 to 2
    Then the command exits 0
    And stderr shows "rounds 1-2 were traced"
    And the trace has these lines, each after its round's prefix
      | round | start                                                  |
      | 1     | effect  verb:strike {"kind":"meter","as":"harbormouse" |
      | 1     | dice    1d20 → 7 = 7 + 30                              |
      | 2     | effect  verb:strike {"kind":"meter","as":"harbormouse" |
      | 2     | dice    2d20 → 8, 2 = 10 + 30                          |
    And the pack bytes are unchanged
    When the pack file rules/verbs.yaml no longer loads
    And the operator traces rounds 1 to 2
    Then the command exits 0
    And the trace has these lines, each after its round's prefix
      | round | start                         |
      | 1     | dice    1d20 → 7 = 7 + 30     |
      | 2     | dice    2d20 → 8, 2 = 10 + 30 |

  Scenario: A round before a hotfix whose stored pack version is missing or damaged prints its intents, rows and a note, and later rounds print in full
    Given a docks session
    When Rowan plays "wait"
    And a pack file gains a byte
    And the operator runs migrate
    And Rowan plays "take lamp_oil"
    And the stored pack version from before the migrate is removed
    And the operator traces rounds 1 to 2
    Then the command exits 0
    And the event words of round 1 are "round intent note row entry"
    And the event words of round 2 are "round intent effect step row entry"
    And the trace has these lines, each after its round's prefix
      | round | start                                                       |
      | 1     | note    not played again: the pack changed after this round |
    When the stored pack version from before the migrate is put back with a damaged file
    And the operator traces rounds 1 to 2
    Then the command exits 0
    And the event words of round 1 are "round intent note row entry"
    And the event words of round 2 are "round intent effect step row entry"

  Scenario: Trace plays the rounds before and after a hotfix again with no temporary folder
    Given a docks session
    When Harbormouse plays "strike briar"
    And a rule file changes what strike does
    And the operator runs migrate
    And Harbormouse plays "strike briar"
    And the operator traces round 1 with no temporary folder
    Then the command exits 0
    And the trace has these lines, each after its round's prefix
      | round | start                     |
      | 1     | dice    1d20 → 7 = 7 + 30 |
    And no traced round prints a note
    When the operator traces round 2 with no temporary folder
    Then the command exits 0
    And the trace has these lines, each after its round's prefix
      | round | start                         |
      | 2     | dice    2d20 → 8, 2 = 10 + 30 |
    And no traced round prints a note

  Scenario: A round inside a journal line of several rounds prints the whole line, with its rows after its last round
    Given a docks session
    And each journal line holds 3 rounds
    When a session plays 3 rounds and closes
    And the operator traces round 2
    Then the command exits 0
    And stderr shows "rounds 1-3 were traced"
    And the trace holds rounds 1 to 3
    And the event words of round 1 are "round effect step"
    And the event words of round 2 are "round"
    And the trace has these lines, each after its round's prefix
      | round | start                 |
      | 3     | row     round_index 3 |

  Scenario Outline: Trace prints the rounds up to round <changed>, which plays differently, as it played again, then the divergence, and not the migrate or the rounds after
    Given a docks session
    When the operator plays 3 rounds
    And what round <changed> showed is changed in its line
    And a pack file gains a byte
    And the operator runs migrate
    And the operator plays 1 rounds
    And the operator traces rounds 1 to 4
    Then the command exits 1
    And the trace holds rounds 1 to <changed>
    And the trace prints no migrate
    And stderr names "round <changed>: what it showed differed"

    Examples:
      | changed |
      | 2       |
      | 3       |

  Scenario: Trace beside a running host reads the rounds committed, and the host commits on
    Given a docks session
    When spook run serves the pack
    And rowan claims, waits and the round commits
    And the operator traces round 1
    Then the command exits 0
    And the trace holds rounds 1 to 1
    When rowan waits and the round commits
    Then the pack is at round 2

  Scenario Outline: Trace refuses rounds <from> to <to>, which the journal does not hold
    Given a docks session
    When the operator plays 2 rounds
    And the operator traces rounds <from> to <to>
    Then the command exits 1
    And stderr shows "<refusal>"

    Examples:
      | from | to | refusal                                                        |
      | 3    | 3  | round 3 is not in the journal [NOT_IN_SPEC]                    |
      | 0    | 2  | rounds 0 to 2 are not a span the journal holds [NOT_IN_SPEC] |
      | 2    | 1  | rounds 2 to 1 are not a span the journal holds [NOT_IN_SPEC] |
