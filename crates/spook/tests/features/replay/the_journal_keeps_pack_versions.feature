Feature: The journal keeps each pack version its rounds ran under

  Scenario: A pack hotfixed three times stores each unchanged file once, and a trim removes the versions neither the base nor a line past it names
    Given a docks session
    And checkpoints are taken every 2 rounds
    When the pack is hotfixed three times, each after 2 rounds, with a one-line rule change and a migrate
    Then state/pack_versions holds 4 pack versions, each whole, and no other file
    And state/pack_versions holds less than twice the size of one copy of the pack files
    When the session plays 2 rounds trimming after 5
    Then the base is the save at round 2
    And state/pack_versions holds 4 pack versions, each whole, and no other file
    When the operator traces rounds 3 to 8
    Then the command exits 0
    And the trace holds rounds 3 to 8
    And no traced round prints a note
    When the session plays 2 rounds trimming after 3
    Then the base is the save at round 6
    And state/pack_versions holds 2 pack versions, each whole, and no other file
    When the session plays 2 rounds trimming after 3
    Then the base is the save at round 8
    And state/pack_versions holds 1 pack versions, each whole, and no other file

  Scenario: A damaged file of the current pack version is stored again at the next open
    Given a docks session
    When the operator opens the pack and closes it
    And a stored file of the pack version is damaged
    And the operator opens the pack and closes it
    Then state/pack_versions holds 1 pack versions, each whole, and no other file

  Scenario: A pack version whose store fails does not stop the pack opening, and the next open stores it whole
    Given a docks session
    When storing the manifest of the pack version fails once
    Then the pack opens with no divergence
    And the injected fault has fired
    And the pack version is not stored
    And the pack opens with no divergence
    And state/pack_versions holds 1 pack versions, each whole, and no other file
