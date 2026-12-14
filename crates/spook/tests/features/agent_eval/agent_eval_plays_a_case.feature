Feature: spook agent-eval plays a frozen case through the model GM

  Scenario: A case plays on a copy of its pack and each trial passes its checks and keeps the GM's transcript, spans and an untouched case
    Given a case where Rowan says "evening" in the docks shop
    And a model that says "Aldric sweeps the shop" and then ends its turn, in each of 2 trials
    When the operator runs agent-eval on the case with 2 trials
    Then the command exits 0
    And agent-eval printed and kept 2 trials, each done with no failure
    And each trial's transcript holds Rowan's speech, the GM's say and the host's reply to it
    And the case and its pack are byte for byte as they were
    And agent-eval's span file holds the case's eval_case span, an eval_trial span with its outcome inside it for each trial, and a gm_turn span inside each trial

  Scenario: A model that stops answering times the trial out while the model is still asked, and its partial transcript is checked
    Given a case where Rowan says "evening" in the docks shop
    And a model that says "Aldric says the ledger is short" and then never answers
    When the operator runs agent-eval on the case with 1 trial and a 5 second timeout
    Then the command exits 0
    And agent-eval printed and kept 1 trial, each timed_out with the failures forbid: "Ledger is short" is in the GM's speech
    And the model was asked twice, and the trial's transcript holds Rowan's speech and the GM's say

  Scenario Outline: A trial reports a refused command, a missing fact and a forbidden fact, and player speech counts for neither
    Given a case where Rowan says "<rowan says>" in the docks shop
    And a model that <model does>
    When the operator runs agent-eval on the case with 1 trial
    Then the command exits 0
    And agent-eval printed and kept 1 trial, each done with the failures <failures>

    Examples:
      | rowan says                          | model does                                                    | failures                                                                                                         |
      | evening                             | says "Aldric says the ledger is short" and then ends its turn | forbid: "Ledger is short" is in the GM's speech                                                                  |
      | evening                             | calls perceive with no as and then ends its turn              | commands: perceive refused: You cannot see that. [UNSCOPED_PERCEIVE]; recall: "aldric" is not in the GM's speech |
      | is Aldric here? the ledger is short | ends its turn without a word                                  | recall: "aldric" is not in the GM's speech                                                                       |

  Scenario Outline: A broken case exits 1 naming what is wrong and where
    Given a broken case where <case>
    When the operator runs agent-eval on the case with 1 trial
    Then the command exits 1
    And agent-eval stopped on an error naming "<error>"

    Examples:
      | case                                            | error                                             |
      | a player claims an actor the pack does not have | seats.jsonl: line 1: the host refused it [SCHEMA] |
      | a line is the GM's and forbid is left out       | seats.jsonl: line 1: connection gm                |
      | gm_turns is 0                                   | case.json: invalid value: integer `0`             |
      | recall is missing                               | case.json: missing field `recall`                 |
      | recall is empty                                 | case.json: recall is empty                        |
      | a recall string is empty                        | case.json: recall holds an empty string           |
      | a forbid string is empty                        | case.json: forbid holds an empty string           |
      | the pack is missing                             | no_pack has no state/save.yaml                    |
