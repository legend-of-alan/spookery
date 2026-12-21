Feature: A perceive names one scope

  Scenario Outline: A perceive of <scope> is refused and writes nothing
    When the GM perceives <scope>
    Then the perceive is refused <code>
    And no pack file changed

    Examples:
      | scope              | code              |
      | the actor "gm"     | UNSCOPED_PERCEIVE |
      | the actor "nobody" | UNKNOWN_ID        |
      | the place "attic"  | UNKNOWN_ID        |

  Scenario: The place and world scopes show an exit not yet revealed to any actor
    Given the shop has an exit revealed by the found_trapdoor flag
    And Mira is standing in the shop
    Then the place scope and the world scope show the shop with the exits "docks_shop.docks_street, stairs locked, trapdoor"

  Scenario: The world scope shows an exit locked after the round that locks it
    Given Mira opened the stair door
    Then the world scope shows the stairs open from both ends
    When Aldric bolts the stairs, whose flag effect on its target sets open on path:stairs to false
    Then the world scope shows the stairs locked from both ends
