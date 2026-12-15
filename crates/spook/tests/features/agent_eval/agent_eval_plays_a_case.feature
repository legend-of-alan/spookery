Feature: spook agent-eval plays a frozen case through the model GM

  Scenario: A case plays on a copy of its pack and each trial keeps the GM's transcript, spans and an untouched case
    Given a case where Rowan says "evening" in the docks shop
    And a model that says a line and then ends its turn, in each of 2 trials
    When the operator runs agent-eval on the case with 2 trials
    Then the command exits 0
    And agent-eval printed and kept 2 trials of each case, each done
    And each trial's transcript holds Rowan's speech, the GM's say and the host's reply to it
    And the case and its pack are byte for byte as they were
    And agent-eval's span file holds the case's eval_case span, an eval_trial span with its outcome inside it for each trial, and a gm_turn span inside each trial

  Scenario: A model that never answers times the trial out while the model is still asked, and agent-eval exits 0
    Given a case where Rowan says "evening" in the docks shop
    And a model that never answers
    When the operator runs agent-eval on the case with 1 trial and a 5 second timeout
    Then the command exits 0
    And agent-eval printed and kept 1 trial of each case, each timed_out
    And the model was asked once, and the trial's transcript holds Rowan's speech and no GM say

  Scenario Outline: A broken case exits 1 naming what is wrong and where
    Given a case where <case>
    When the operator runs agent-eval on the case with 1 trial
    Then the command exits 1
    And agent-eval stopped on an error naming "<error>"

    Examples:
      | case                                            | error                                         |
      | a player claims an actor the pack does not have | seats.jsonl: line 1: the host refused it [SCHEMA] |
      | a line is the GM's                              | seats.jsonl: line 1: connection gm            |
      | gm_turns is 0                                   | case.json: invalid value: integer `0`         |
      | the pack is missing                             | no_pack has no state/save.yaml                |
