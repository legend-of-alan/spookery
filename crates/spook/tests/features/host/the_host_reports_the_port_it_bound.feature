Feature: The host reports the port it bound

  Scenario: A host started on port 0 reports its game port and its log file
    Given a docks session
    When the host listens on port 0
    Then the host reports the game port
    And the host names its log file in the directory it started in, and the file says the pack opened
    And the pack holds no log file

  Scenario: Two hosts started on port 0 at the same time run independently with distinct ports and log files
    Given a docks session
    When two hosts listen on port 0 at the same time
    Then the hosts report distinct addresses
    And the hosts name different log files
    When each host runs its player's wait
    And the first host stops
    Then the second host runs its player's next wait
