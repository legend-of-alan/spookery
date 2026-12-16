Feature: spook agent-eval compare judges two runs of the same cases in both orders

  Scenario Outline: A dimension is won only by the side the judge picks in both orders, and any other answer is unsure
    Given two runs of one case, where A's GM says "alpha" in 1 trial and B's says "beta" in 1 trial
    And a judge that answers <answers>
    When the operator compares the two runs
    Then the command exits 0
    And the comparison judged trial 1 <verdicts>
    And agent-eval compare warned <warning_count> times that the judge's record_verdict is invalid

    Examples:
      | answers                                                                   | verdicts          | warning_count |
      | "first first tie", then "second second tie"                               | a, a, tie         | 0             |
      | "second first tie", then "first first first"                              | b, unsure, unsure | 0             |
      | invalid arguments, then "second second second", then "first first first" | b, b, b           | 1             |

  Scenario: The judge reads both orders under the rubric with only its own tool, forced by name, and sees each transcript's host lines
    Given two runs of one case, where A's GM says "alpha" in 1 trial and B's says "beta" in 1 trial
    And a judge that answers "first first tie", then "second second tie"
    When the operator compares the two runs
    Then the command exits 0
    And the judge was asked twice under the rubric with the run's model, with record_verdict forced as its only tool, on coherence, fun_and_immersion and challenge
    And the judge read alpha's transcript before beta's, then beta's before alpha's, each with its committed line and without its hello
    And agent-eval's span file holds an eval_judge span for trial 1 with both chat spans inside it

  Scenario: A case played twice on each side gets one variety verdict from all its trials
    Given two runs of one case, where A's GM says "alpha" in 2 trials and B's says "beta" in 2 trials
    And a judge that answers "first first first", then "second second second", then "tie first tie", then "tie tie tie", then "first", then "second"
    When the operator compares the two runs
    Then the command exits 0
    And the judge's last two requests ask only for variety on Play 1 and Play 2 of each run, A's set first and then B's
    And agent-eval compare printed:
      """
      case             dimension            pairs  A  B  tie  unsure
      docks_greeting   coherence                2  1  0    1       0
      docks_greeting   fun_and_immersion        2  1  0    0       1
      docks_greeting   challenge                2  1  0    1       0
      docks_greeting   variety                  1  1  0    0       0
      total            coherence                2  1  0    1       0
      total            fun_and_immersion        2  1  0    0       1
      total            challenge                2  1  0    1       0
      total            variety                  1  1  0    0       0
      unsure: docks_greeting/2 fun_and_immersion
      not done: A 0, B 0
      """

  Scenario: A pair whose trial timed out and a trial only one run has are listed and not judged
    Given two runs of one case, where A's GM says "alpha" in 2 trials and B's says "beta" in 1 trial that timed out
    And a judge that is never asked
    When the operator compares the two runs
    Then the command exits 0
    And the judge was never asked
    And agent-eval compare printed:
      """
      case             dimension            pairs  A  B  tie  unsure
      not judged: docks_greeting/1 A done, B timed_out
      not done: A 0, B 1
      """
    And comparison.json lists trial 1 as not judged with A done and B timed_out, and counts B's trial as not done
    And agent-eval compare warned that it skipped docks_greeting/2, which only run A has

  Scenario Outline: A judge error stops the compare with exit code 1
    Given two runs of one case, where A's GM says "alpha" in 1 trial and B's says "beta" in 1 trial
    And a judge that answers <answers>
    When the operator compares the two runs
    Then the command exits 1
    And agent-eval stopped on an error naming "<error>"

    Examples:
      | answers                                    | error                                            |
      | 401                                        | model call returned 401                          |
      | plain text                                 | the judge replied without a record_verdict call  |
      | invalid arguments, then invalid arguments  | the judge's record_verdict is still invalid      |
