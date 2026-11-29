Feature: A verb refused in its round says why

  Scenario: A verb refused in its round says why
    Given a docks table
    When play joins the table as "harbormouse"
    And play types "take stick"
    Then play's error shows "The session does not understand that. Type help. [NOT_IN_SPEC]"
    When play types "wield tonic"
    Then play's error shows "That is not a weapon. [NOT_A_WEAPON]"
    And play's error shows "[NOT_IN_SPEC]" once
    And play's error shows "[NOT_A_WEAPON]" once
    And play shows no protocol JSON

  Scenario: A refused NPC habit sends no player message
    Given Bram's habit takes a tonic that is not there
    When the player waits for the resume
    Then the player sees no refused message
    And Bram does not have flag grabbed
