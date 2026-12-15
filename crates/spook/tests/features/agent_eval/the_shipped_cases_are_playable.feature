Feature: The cases shipped in crates/agent-eval/cases run on the docks pack

  Scenario: Every shipped case plays to done against a model that ends its turn at once
    Given a model that ends every turn at once
    When the operator runs agent-eval on every shipped case with 1 trial
    Then the command exits 0
    And agent-eval printed and kept 1 trial of every shipped case, each done
