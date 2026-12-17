Feature: The CLI prints usage

  Scenario: spook --help prints usage
    When the operator asks spook for help
    Then the command exits 0
    And stdout shows usage
    And stderr is empty

  Scenario Outline: A command's help prints usage
    When the operator asks the "<command>" command for help
    Then the command exits 0
    And stdout shows usage
    And stderr is empty

    Examples:
      | command            |
      | run                |
      | play               |
      | gm                 |
      | ai-gm              |
      | agent-eval         |
      | agent-eval run     |
      | agent-eval compare |
      | round              |
      | status             |
      | migrate            |
      | check              |
      | new                |
      | fork               |
      | trace              |
      | verify             |

  Scenario Outline: A mistyped or missing command, or a value out of range, is a usage error
    When the operator runs spook with the arguments "<arguments>"
    Then the command exits 2
    And stderr shows <shown>
    And stdout is empty

    Examples:
      | arguments              | shown               |
      | rnu x                  | usage               |
      |                        | usage               |
      | run x --trim-after 0   | the invalid value 0 |
      | round x --trim-after 0 | the invalid value 0 |
