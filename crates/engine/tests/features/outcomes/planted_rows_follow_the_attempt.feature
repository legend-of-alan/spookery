Feature: Planted rows follow the attempt

  Scenario: A do: list flags Mira on both outcomes, success: and miss: lists each flag her on their own outcome, and each mark's round ends at world_time 1085
    When Rowan's marks at Mira are played
    Then with a do: list, Mira is flagged marked at success_at 0 and at 14
    And with success: and miss: lists, Mira is flagged marked at success_at 0 and missed at 14
    And each mark's round ends at world_time 1085
