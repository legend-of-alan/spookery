Feature: A world change rule runs once per change

  Scenario: Two players see one narrate and one add for one dawn crossing
    Given world/meters.yaml declares a "dawn" meter at 1
    And story/vigil.yaml has a change rule that watches dawn cross "<=0"
    And that rule narrates "The sun is up." and adds 1 to meter morning of "world"
    And rowan and nell are present
    When a rule adds -1 to meter dawn of "world"
    Then rowan and nell each see "The sun is up." once
    And the world's morning is 1

  Scenario: With no player in the session the crossing still runs its rule
    Given world/meters.yaml declares a "dawn" meter at 1
    And story/vigil.yaml has a change rule that watches dawn cross "<=0" and adds 1 to meter morning of "world"
    And no player is in the session
    When a habit adds -1 to meter dawn of "world"
    Then the world's morning is 1
    And spook verify passes on this pack
