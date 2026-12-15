Feature: Every case shipped in crates/agent-eval/cases runs to done

  Scenario: Every shipped case plays to done against a model that ends its turn at once
    Given a model that ends every turn at once
    When the operator runs agent-eval on every shipped case with 1 trial and a 10 second timeout
    Then the command exits 0
    And agent-eval printed and kept 1 trial of each case, each done
