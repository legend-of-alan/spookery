Feature: A queued wait survives the claim

  Scenario: A queued wait outlasts wakes while the player drops and claims again
    When a queued wait meets wakes while the player drops and claims again

  Scenario: An early wake after a commit does not play a round
    When a committed wait wakes early

  Scenario: A due wake applies the queued wait once
    When a queued wait is due
