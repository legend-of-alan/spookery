Feature: spook agent-eval compare judges two out folders of the same cases in both orders

  Scenario Outline: A dimension is won only by the side the judge picks in both orders, and any other answer is unsure
    Given two out folders of one case, where A's GM says "alpha" in 1 trial and B's says "beta" in 1 trial
    And a judge that answers <answers>
    When the operator compares the two out folders
    Then the command exits 0
    And the comparison judged trial 1 <verdicts>
    And agent-eval compare warned <warning_count> times that the judge's record_verdict is invalid

    Examples:
      | answers                                                                   | verdicts          | warning_count |
      | "first first tie", then "second second tie"                               | a, a, tie         | 0             |
      | "second first tie", then "first first first"                              | b, unsure, unsure | 0             |
      | invalid arguments, then "second second second", then "first first first" | b, b, b           | 1             |

  Scenario: The judge reads both orders under the rubric with only its own tool, forced by name, sees each transcript's host lines, and is asked once more with the error, all inside one eval_judge span
    Given two out folders of one case, where A's GM says "alpha" in 1 trial and B's says "beta" in 1 trial
    And a judge that answers invalid arguments, then "first first tie", then "second second tie"
    When the operator compares the two out folders
    Then the command exits 0
    And the judge was asked under the rubric with the run's model, with record_verdict forced as its only tool, on coherence, fun_and_immersion and challenge
    And the judge was asked once more after its invalid record_verdict, with its call and the error as the tool's answer
    And the judge read alpha's transcript before beta's, then beta's before alpha's, each with its committed line and without its hello
    And the comparison kept the reason of each order's answer, A first and then B first
    And agent-eval's span file holds an eval_judge span for trial 1 with its three chat spans inside it

  Scenario: A case played twice on each side gets one variety verdict from all its trials, and the totals add up every case
    Given two out folders of one case, where A's GM says "alpha" in 2 trials and B's says "beta" in 2 trials
    And a second case each side played once
    And a judge that answers "first first first", then "second second second", then "tie first tie", then "tie tie tie", then "first", then "second", then "second second second", then "first first first"
    When the operator compares the two out folders
    Then the command exits 0
    And the judge's 5th and 6th requests ask only for variety on Play 1 and Play 2 of each side, A's set first and then B's
    And agent-eval compare printed:
      """
      case             dimension            pairs  A  B  tie  unsure
      docks_greeting   coherence                2  1  0    1       0
      docks_greeting   fun_and_immersion        2  1  0    0       1
      docks_greeting   challenge                2  1  0    1       0
      docks_greeting   variety                  1  1  0    0       0
      docks_parting    coherence                1  0  1    0       0
      docks_parting    fun_and_immersion        1  0  1    0       0
      docks_parting    challenge                1  0  1    0       0
      total            coherence                3  1  1    1       0
      total            fun_and_immersion        3  1  1    0       1
      total            challenge                3  1  1    1       0
      total            variety                  1  1  0    0       0
      unsure: docks_greeting/2 fun_and_immersion
      not done: A 0, B 0
      """

  Scenario: A pair whose trial timed out and a trial only one side has are listed and not judged, and leave too few pairs for variety
    Given two out folders of one case, where A's GM says "alpha" in 3 trials and B's says "beta" in 2 trials, the first of which timed out
    And a judge that answers "tie tie tie", then "tie tie tie"
    When the operator compares the two out folders
    Then the command exits 0
    And the judge was asked 2 times
    And agent-eval compare printed:
      """
      case             dimension            pairs  A  B  tie  unsure
      docks_greeting   coherence                1  0  0    1       0
      docks_greeting   fun_and_immersion        1  0  0    1       0
      docks_greeting   challenge                1  0  0    1       0
      total            coherence                1  0  0    1       0
      total            fun_and_immersion        1  0  0    1       0
      total            challenge                1  0  0    1       0
      not judged: docks_greeting/1 A done, B timed_out
      not done: A 0, B 1
      """
    And comparison.json lists trial 1 as not judged with A done and B timed_out, and counts B's trial as not done
    And agent-eval compare warned that it skipped docks_greeting/3, which only side A has

  Scenario: A missing out folder stops the compare with exit code 1 before the judge is asked
    Given two out folders of one case, where A's GM says "alpha" in 1 trial and B's says "beta" in 1 trial
    And side B's out folder is missing
    And a judge that is never asked
    When the operator compares the two out folders
    Then the command exits 1
    And agent-eval stopped on an error naming "runs/b"
    And the judge was asked 0 times

  Scenario Outline: A judge error stops the compare with exit code 1, naming the pair
    Given two out folders of one case, where A's GM says "alpha" in 1 trial and B's says "beta" in 1 trial
    And a judge that answers <answers>
    When the operator compares the two out folders
    Then the command exits 1
    And agent-eval stopped on an error naming "docks_greeting/1: <error>"

    Examples:
      | answers                                   | error                                           |
      | 401                                       | model call returned 401                         |
      | plain text                                | the judge replied without a record_verdict call |
      | invalid arguments, then invalid arguments | the judge's record_verdict is still invalid     |
