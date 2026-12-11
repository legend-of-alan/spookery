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
      | command |
      | run     |
      | play    |
      | gm      |
      | ai-gm   |
      | round   |
      | status  |
      | migrate |
      | check   |
      | new     |
      | fork    |
      | verify  |

  Scenario Outline: A mistyped or missing command is a usage error
    When the operator runs spook with the arguments "<arguments>"
    Then the command exits 2
    And stderr shows usage
    And stdout is empty

    Examples:
      | arguments |
      | rnu x     |
      |           |
