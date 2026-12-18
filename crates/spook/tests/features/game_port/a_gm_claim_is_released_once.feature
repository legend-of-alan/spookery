Feature: A GM claim is released once

  Scenario: A released GM claim is confirmed and a player can then claim
    Given a docks session with a GM
    When the GM releases its claim
    Then the host confirms the GM claim is released
    And a player can claim and wait

  Scenario: A closed GM session cannot call tools
    Given a docks session with a GM
    When the GM releases its claim and keeps the session
    Then the host confirms the GM claim is released
    When another GM connects
    And the closed session calls say
    Then that call is refused and nothing was written

  Scenario: A release with a key is refused SCHEMA and the GM can still say
    Given a docks session with a GM
    When the GM calls release with a key
    Then that call is refused with "SCHEMA"
    And the GM can still say

  Scenario: A released GM claim's token takes nothing back
    Given a docks session with a GM on the game port, served in this process
    When the GM releases its claim on the game port
    Then the GM's claim with its token is refused with "UNKNOWN_ID"
