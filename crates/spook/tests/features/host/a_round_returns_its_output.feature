Feature: A round returns its output

  Scenario: A GM commit that fast-forwards still reports the committed round's rolls
    Given a docks session with a GM and a travelling wren claimed
    When the GM queues "exert" for "rowan"
    And the GM queues "hit" for "rowan"
    And the GM queues a 10-tick travel for "rowan"
    And the GM commits the round
    Then the commit reply lists one roll
    And the commit reply lists the committed round's dice line

  Scenario: A busy refusal with no GM refreshes every player
    Given a docks session with rowan and wren claimed and no GM
    And both players are travelling
    When "rowan" sends a verb
    Then "rowan" gets a refused line with code BUSY
    And each player then gets a resume line and a perceive line
    And the host prints its status once
