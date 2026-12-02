Feature: Only loopback binds

  Scenario Outline: Every command refuses an open address before the pack opens
    Given a docks table
    When the operator passes "<addr>" as --addr <placement> <command>
    Then the command exits 1
    And stderr is NOT_IN_SPEC
    And stdout is empty
    And the pack bytes are unchanged

    Examples:
      | command | addr          | placement |
      | run     | 0.0.0.0       | after     |
      | play    | 0.0.0.0       | after     |
      | gm      | 0.0.0.0       | after     |
      | ai-gm   | 0.0.0.0       | after     |
      | round   | 0.0.0.0       | after     |
      | round   | 10.0.0.1:9737 | after     |
      | status  | 0.0.0.0       | after     |
      | status  | 10.0.0.1:9737 | after     |
      | migrate | 0.0.0.0       | after     |
      | check   | 0.0.0.0       | after     |
      | verify  | 10.0.0.1:9737 | after     |
      | migrate | 10.0.0.1:9737 | after     |
      | new     | 0.0.0.0       | after     |
      | play    | 0.0.0.0       | before    |

  Scenario: Run help names the default loopback address
    When the operator asks the "run" command for help
    Then the command exits 0
    And stdout shows usage
    And stdout names the default loopback address
