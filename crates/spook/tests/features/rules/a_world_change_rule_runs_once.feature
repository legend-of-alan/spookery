Feature: A world change rule runs once per change

  Scenario: One dawn crossing shows its text once to each player and adds once
    Given world/meters.yaml declares a "dawn" meter at 1
    And story/vigil.yaml has a change rule that watches dawn cross "<=0"
    And that rule shows "The sun is up." and adds 1 to meter morning of "world"
    And rowan and nell are present
    When a rule adds -1 to meter dawn of "world"
    Then rowan and nell are each shown "The sun is up." once
    And the world's morning is 1

  Scenario: With nobody present the crossing still runs its rule
    Given world/meters.yaml declares a "dawn" meter at 1
    And story/vigil.yaml has a change rule that watches dawn cross "<=0" and adds 1 to meter morning of "world"
    And nobody is present
    When a habit adds -1 to meter dawn of "world"
    Then the world's morning is 1
    And spook verify passes on this pack
