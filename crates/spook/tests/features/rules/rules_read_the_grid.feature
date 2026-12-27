Feature: Rules read the grid

  In the yard, 3,1 is a ridge two high and 1,4 is one high, 4,3 blocks sight alone and 1,3
  projectiles alone, and 5,4 has the tag shade. Briar stands on 3,0, which has the tag ruts, and
  Mira is in another area.

  Scenario Outline: From <from>, "<line>" whose if is <cond> <outcome>
    Given the yard's verb "spot" of target <target> asks "<cond>"
    And harbormouse stands at <from> in gate_yard
    When Harbormouse types "<line>"
    Then harbormouse's spot <outcome>

    Examples: tile_tag
      | cond                                 | target | from | line       | outcome    |
      | tile_tag: { tag: shade }             | none   | 5,4  | spot       | lands      |
      | tile_tag: { tag: shade }             | none   | 5,3  | spot       | is refused |
      | tile_tag: { of: target, tag: shade } | tile   | 0,0  | spot 5,4   | lands      |
      | tile_tag: { of: target, tag: shade } | tile   | 0,0  | spot 5,3   | is refused |
      | tile_tag: { of: target, tag: shade } | tile   | 0,0  | spot 6,4   | is refused |
      | tile_tag: { of: target, tag: shade } | actor  | 5,4  | spot briar | is refused |
      | tile_tag: { of: target, tag: ruts }  | actor  | 5,4  | spot briar | lands      |

    Examples: within
      | cond                                        | target | from | line       | outcome    |
      | within: { tiles: 2 }                        | actor  | 5,2  | spot briar | lands      |
      | within: { tiles: 2 }                        | actor  | 5,3  | spot briar | is refused |
      | within: { tiles: 2 }                        | tile   | 0,0  | spot 2,2   | lands      |
      | within: { tiles: 2 }                        | tile   | 0,0  | spot 3,0   | is refused |
      | within: { from: briar, to: self, tiles: 1 } | none   | 2,1  | spot       | lands      |
      | within: { from: briar, to: self, tiles: 1 } | none   | 1,0  | spot       | is refused |
      | within: { to: mira, tiles: 100 }            | none   | 2,0  | spot       | is refused |
      | not: { within: { to: mira, tiles: 100 } }   | none   | 2,0  | spot       | lands      |

    Examples: line_clear
      | cond                                                | target | from | line       | outcome    |
      | line_clear: { layer: projectiles }                  | tile   | 2,1  | spot 4,1   | is refused |
      | line_clear: { layer: projectiles }                  | tile   | 3,1  | spot 5,1   | lands      |
      | line_clear: { layer: sight }                        | tile   | 3,3  | spot 5,3   | is refused |
      | line_clear: { layer: projectiles }                  | tile   | 3,3  | spot 5,3   | lands      |
      | line_clear: { layer: sight }                        | tile   | 3,3  | spot 4,3   | lands      |
      | line_clear: { layer: sight }                        | actor  | 3,2  | spot briar | is refused |
      | line_clear: { from: briar, to: self, layer: sight } | none   | 3,2  | spot       | is refused |
      | line_clear: { layer: sight }                        | tile   | 3,2  | spot 5,4   | is refused |
      | line_clear: { layer: sight }                        | tile   | 3,4  | spot 5,3   | is refused |
      | line_clear: { layer: sight }                        | tile   | 0,2  | spot 2,3   | lands      |
      | line_clear: { layer: projectiles }                  | tile   | 0,3  | spot 2,3   | is refused |
      | line_clear: { layer: sight }                        | tile   | 0,3  | spot 2,3   | lands      |
      | line_clear: { layer: sight }                        | tile   | 0,4  | spot 2,4   | lands      |
      | line_clear: { to: mira, layer: sight }              | none   | 2,0  | spot       | is refused |
      | not: { line_clear: { to: mira, layer: sight } }     | none   | 2,0  | spot       | lands      |
