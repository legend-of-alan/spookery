Feature: A verb refused in its round says why

  Scenario: A verb refused in its round says why
    Given a docks session
    When play joins the session as "harbormouse"
    And play types "take stick"
    Then play's error shows "The session does not understand that. Type help. [NOT_IN_SPEC]"
    When play types "equip tonic"
    Then play's error shows "That is not gear you can equip. [NOT_GEAR]"
    And play's error shows "[NOT_IN_SPEC]" once
    And play's error shows "[NOT_GEAR]" once
    And play shows no protocol JSON
