Feature: A pack's assets are served by hash

  Scenario: The game port serves the bundle a login names, by its hash and to loopback only
    Given a docks session
    When a player connects to the game port
    Then a GET of the login's asset bundle returns exactly its bytes, which hash to its hash
    And the asset bundle has a 6 by 5 grid for "gate_yard" with 3 painted rects, and a max_climb of 1
    And a GET of another hash is answered with 404
    And a GET of the login's asset bundle for the host "example.com" is answered with 403

  Scenario: A client downloads a pack's assets once, and again when its copy is damaged
    Given a docks session
    And a client that has cached no assets
    When a player connects to the game port
    And the client caches the assets the login names
    And the cached assets are dated 1970
    And the client caches the assets the login names
    Then the cached assets are still dated 1970
    When the cached assets are damaged
    And the client caches the assets the login names
    Then the client has cached the pack's assets

  Scenario: Play caches a pack's assets
    Given a docks session
    And a client that has cached no assets
    When play joins the session as "rowan"
    Then the client has cached the pack's assets
