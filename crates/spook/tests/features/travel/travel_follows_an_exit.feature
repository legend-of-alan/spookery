Feature: Travel follows an exit

  Scenario Outline: A live travel with no exit stays put, and the street exit moves when named by <named by>
    Given a docks session with a claimed PC
    When the player travels to "mira_rooms"
    Then world_time is 1080
    And Rowan is in docks_shop
    When the player travels to "<words>"
    Then world_time reaches 1081
    And Rowan is in docks_street

    Examples:
      | named by        | words                   |
      | the area's id   | docks_street            |
      | the area's name | Docks Street            |
      | the exit's id   | docks_shop.docks_street |

  Scenario: A word two exits answer to is refused with both exit ids, and the exit's name picks one
    Given a docks session with a claimed PC and a second exit to the street, alley, named back door
    When the player travels to "Docks Street"
    Then the player is refused with "AMBIGUOUS_NAME: Docks Street: alley, docks_shop.docks_street"
    And Rowan is in docks_shop
    When the player travels to "back door"
    Then Rowan is in docks_street

  Scenario: An exit is taken from its own tile
    Given rowan is claimed and stands at 1,1 in docks_shop
    When the player travels to "docks_street"
    Then the player is refused with "NOT_AT_EXIT: 2,0"
    And rowan stands at 1,1 in docks_shop, facing s

  Scenario Outline: An arrival <where> and faces <rotation> when to_rotation is <to_rotation>
    Given the shop's exit to the street leads to <to_tile> with to_rotation <to_rotation>
    And rowan stands at 2,0 in docks_shop, facing e
    When Rowan types "travel docks_street"
    Then rowan stands at <tile> in docks_street, facing <rotation>

    Examples:
      | where                       | to_tile | to_rotation | tile | rotation |
      | lands on an open to_tile    | 0,3     | n           | 0,3  | n        |
      | lands on an open to_tile    | 0,3     | unset       | 0,3  | e        |
      | steps aside for Wren on 2,0 | 2,0     | w           | 1,0  | w        |
