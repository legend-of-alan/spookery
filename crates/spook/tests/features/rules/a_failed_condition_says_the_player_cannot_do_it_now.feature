Feature: A failed condition says the player cannot do it now

  Scenario: A verb whose condition does not hold says the player cannot do it now
    Given a docks session where the yard's pry needs a world flag nobody set
    When play joins the session as "harbormouse"
    And play types "pry"
    Then play's error shows "You cannot do that right now. [INELIGIBLE]"
    And world_time is 1080
