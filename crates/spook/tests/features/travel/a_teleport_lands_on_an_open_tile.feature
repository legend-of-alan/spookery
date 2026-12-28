Feature: A teleport lands on an open tile

  Scenario Outline: A teleport <where>
    Given the verb "blink" of target <target> moves its actor by "<move>"
    And harbormouse stands at 0,4 in gate_yard, facing e
    When Harbormouse types "<line>"
    Then harbormouse stands at <tile> in <area>, facing <rotation>

    Examples:
      | where                                  | target | move                                    | line      | area         | tile | rotation |
      | lands on its position and turns        | none   | to: loft, position: [1, 2], rotation: w | blink     | loft         | 1,2  | w        |
      | without a rotation keeps the actor's   | none   | to: loft, position: [1, 2]              | blink     | loft         | 1,2  | e        |
      | without a position lands on entry_tile | none   | to: wheel_shed                          | blink     | wheel_shed   | 3,1  | e        |
      | without either lands on the first tile | none   | to: loft                                | blink     | loft         | 0,0  | e        |
      | steps aside for an actor on its tile   | none   | to: docks_street, position: [4, 1]      | blink     | docks_street | 3,0  | e        |
      | needs no exit to the area              | none   | to: mira_rooms, position: [1, 1]        | blink     | mira_rooms   | 1,1  | e        |
      | moves inside the actor's own area      | none   | to: here, position: [5, 4]              | blink     | gate_yard    | 5,4  | e        |
      | lands on the tile the player names     | tile   | to: target                              | blink 5,4 | gate_yard    | 5,4  | e        |
      | steps aside for an actor on that tile  | tile   | to: target                              | blink 3,0 | gate_yard    | 2,0  | e        |
      | passes over every tile next to one     | none   | to: hall, position: [0, 0]              | blink     | hall         | 2,0  | e        |
      | passes over a blocking tile beside one | tile   | to: target                              | blink 3,3 | gate_yard    | 3,2  | e        |

  Scenario Outline: A teleport <where> is refused
    Given the verb "blink" of target <target> moves its actor by "<move>"
    And harbormouse is claimed and stands at 0,4 in gate_yard
    When harbormouse plays "<line>"
    Then the player is refused with "<code>"
    And harbormouse stands at 0,4 in gate_yard, facing s

    Examples:
      | where                          | target | move                       | line      | code          |
      | onto a named blocking tile     | tile   | to: target                 | blink 1,1 | BLOCKED       |
      | onto a named tile off the grid | tile   | to: target                 | blink 6,0 | OUT_OF_BOUNDS |
      | onto a blocking tile it holds  | none   | to: here, position: [1, 1] | blink     | BLOCKED       |
      | into an area with no open tile | none   | to: closet                 | blink     | OCCUPIED      |
