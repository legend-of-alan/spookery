Feature: A strike fight runs through play

  Scenario: Harbormouse's strikes through play drop Briar to zero, and replay reproduces the save
    Given a docks session
    When play joins a session on a paused clock as "harbormouse"
    And play types "strike briar" and a heartbeat runs it
    And play types "strike briar" and a heartbeat runs it
    And play types "strike briar" and a heartbeat runs it
    And play types "strike briar" and a heartbeat runs it
    Then play shows 3 successful rolls
    And briar's hp is 0
    And spook verify passes
