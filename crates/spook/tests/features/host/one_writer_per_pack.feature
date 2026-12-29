Feature: One writer per pack

  Scenario: spook round is refused while spook run holds the pack
    Given spook run is serving a docks session
    When the host runs spook round on that pack
    Then spook round exits non-zero with COMMIT_CONFLICT
    And the state is unchanged

  Scenario: spook migrate is refused while spook run holds the pack
    Given spook run is serving a docks session
    When the host runs spook migrate on that pack
    Then spook migrate exits non-zero with COMMIT_CONFLICT
    And the state is unchanged

  Scenario: the session keeps a verifiable journal after a refused round
    Given spook run is serving a docks session
    And spook round was refused
    When a claimed PC plays a verb
    And spook run stops
    Then spook verify passes

  Scenario: spook run stopped with a GM exits and frees the pack
    Given spook run is serving a docks session
    When spook run is stopped while a GM is in the session
    Then spook run exits 0
    And the pack can be opened again

  Scenario Outline: spook <command> on a path that is not a pack says NOT_IN_SPEC
    When the host runs spook <command> on a missing pack
    Then spook <command> exits non-zero with NOT_IN_SPEC

    Examples:
      | command |
      | round   |
      | migrate |
