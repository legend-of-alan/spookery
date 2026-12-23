Feature: A GM claim is released once

  Scenario: A released GM claim is confirmed and a player can then claim
    Given a docks session with a GM
    When the GM releases its claim
    Then the host confirms the GM claim is released
    And a player can claim and wait

  Scenario: A GM that released its claim cannot say a line
    Given a docks session with a GM
    When the GM releases its claim and stays connected
    Then the host confirms the GM claim is released
    When another GM connects on the game port
    And the released GM says a line
    Then that command is refused and nothing was written

  Scenario: A release with a key is refused SCHEMA and the GM can still say
    Given a docks session with a GM
    When the GM sends release with a key
    Then that command is refused with "SCHEMA"
    And the GM can still say

  Scenario: A released GM claim's token takes nothing back
    Given a docks session with a GM
    When the GM releases its claim and stays connected
    Then the GM's claim with its token is refused with "UNKNOWN_ID"
