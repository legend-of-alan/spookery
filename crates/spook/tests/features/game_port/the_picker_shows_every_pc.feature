Feature: The character picker shows every PC

  Scenario: With every PC taken play lists them all as in use
    Given a docks session with three claimed PCs
    When the operator runs play on that session
    Then the command exits 0
    And stdout shows the picker:
      """
      Choose a character:
      Harbormouse (in use)
      Rowan (in use)
      Wren (in use)
      None is free.
      """

  Scenario: With three PCs claimed play lists the free PC and refuses it as full
    Given a docks session whose pack defines four PCs
    When three players claim
    And another play picks lark on that session
    Then the command exits 1
    And stderr shows "The session is full. [SESSION_FULL]"
    And save.yaml is unchanged since the session opened
    And stdout shows the picker:
      """
      Choose a character:
      Harbormouse (in use)
      Lark
      Rowan (in use)
      Wren (in use)
      """

  Scenario: A player picks a character by the name the picker shows
    Given a docks session
    When play joins the session as "Harbormouse"
    Then stdout shows the picker:
      """
      Choose a character:
      Harbormouse
      Rowan
      Wren
      """
    And play shows "Gate Yard"
    And the present actor is harbormouse
