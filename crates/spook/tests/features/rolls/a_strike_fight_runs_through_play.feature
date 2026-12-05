Feature: A strike fight runs through play

  Scenario: Harbormouse's strikes through play drop Briar to zero, and replay reproduces the save
    Given a docks session
    When play joins the session as "harbormouse"
    And play types "strike briar"
    And play types "strike briar"
    And play types "strike briar"
    And play types "strike briar"
    Then play shows 3 successful rolls
    And briar's hp is 0
    And spook verify passes
