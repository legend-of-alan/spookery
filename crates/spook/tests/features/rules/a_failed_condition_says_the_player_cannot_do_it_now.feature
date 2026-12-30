Feature: A failed condition says the player cannot do it now

  Scenario: A verb whose `if` does not hold says the player cannot do it now
    Given a docks session where the yard's pry needs a world flag nobody set
    When play joins the session as "harbormouse"
    And play types "pry"
    Then play's error shows "[INELIGIBLE]"
    And the host status shows no queued verb
    And harbormouse has run no verb

  Scenario Outline: A verb whose `if` joins conditions with all, any or not queues only when it holds
    Given a docks session where the yard's pry needs "<condition>"
    When play joins the session as "harbormouse"
    And play types "pry"
    Then <outcome>

    Examples:
      | condition                                   | outcome                               |
      | all of being in the yard and the unset flag | play's error shows "[INELIGIBLE]"     |
      | any of being in the yard and the unset flag | play shows "Your action is queued."   |
      | not the unset flag                          | play shows "Your action is queued."   |
      | not being in the yard                       | play's error shows "[INELIGIBLE]"     |
