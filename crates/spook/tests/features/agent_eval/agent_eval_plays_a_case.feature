Feature: spook agent-eval plays a frozen case through the model GM

  Scenario: A case plays on a copy of its pack and each trial keeps the GM's transcript, spans and an untouched case
    Given a case where Rowan says "evening" in the docks shop
    And a model that says a line and then ends its turn, in each of 2 trials
    When the operator runs agent-eval on the case with 2 trials
    Then the command exits 0
    And the run printed and kept 2 trials, each done
    And each trial's transcript holds the world it started from, Rowan's speech, the GM's say and the host's reply to it
    And the case and its pack are byte for byte as they were
    And the span file holds the case's eval_case span, an eval_trial span with its outcome inside it for each trial, and a gm_turn span inside each trial

  Scenario Outline: A case the host cannot play stops the run with exit code 1, and a model that never answers times the trial out
    Given a case where <case>
    And a model that <model>
    When the operator runs agent-eval on the case with 1 trial and <timeout>
    Then the command exits <exit code>
    And <result>

    Examples:
      | case                                            | model         | timeout                   | exit code | result                                                                     |
      | a player claims an actor the pack does not have | ends its turn | the default timeout       | 1         | the run stopped on an error naming "seats.jsonl: line 1: the host refused it [SCHEMA]" |
      | a line is the GM's                              | ends its turn | the default timeout       | 1         | the run stopped on an error naming "seats.jsonl: line 1: connection gm"   |
      | gm_turns is 0                                   | ends its turn | the default timeout       | 1         | the run stopped on an error naming "case.json: invalid value: integer `0`" |
      | the pack is missing                             | ends its turn | the default timeout       | 1         | the run stopped on an error naming "no_pack has no state/save.yaml"        |
      | Rowan says "evening" in the docks shop          | never answers | a 1 second timeout        | 0         | the run printed and kept 1 trial, each timed_out                           |
