Feature: Planted rows follow the attempt

  Scenario: A do: list runs on both outcomes, and success: and miss: lists each run on their own
    When Rowan's marks at Mira are played
    Then with a do: list, Mira is flagged marked at success_at 0 and at 14
    And with success: and miss: lists, Mira is flagged marked at success_at 0 and missed at 14
    And each mark's round ends at world_time 1085
