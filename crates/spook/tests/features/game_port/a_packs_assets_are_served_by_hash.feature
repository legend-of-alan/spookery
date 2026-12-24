Feature: A pack's assets are served by hash

  Scenario: The game port serves the bundle a login names, by its hash and to loopback only
    Given a docks session
    When a player connects to the game port
    Then a GET of the login's asset bundle returns exactly its bytes, which hash to its hash
    And a GET of another hash is answered with 404
    And a GET of the login's asset bundle for the host "example.com" is answered with 403

  Scenario: A pack without assets names no asset bundle
    Given a docks session without assets
    When a player connects to the game port
    Then the login names no asset bundle

  Scenario: Play keeps a pack's assets for its next session, and fetches a damaged copy again
    Given a docks session
    And play has kept no assets
    When play joins the session as "rowan"
    Then play has kept the pack's assets
    When the kept assets are dated 1970
    And play joins the session as "rowan"
    Then the kept assets are still dated 1970
    When the kept assets are damaged
    And play joins the session as "rowan"
    Then play has kept the pack's assets
