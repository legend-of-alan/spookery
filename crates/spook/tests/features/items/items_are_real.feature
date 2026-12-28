Feature: Items are real

  Scenario: Tonic is used up
    Given harbormouse holds 1 tonic and has 3 of 10 hp
    When Harbormouse types "use tonic"
    Then harbormouse has 7 hp and 0 tonic
    And "use tonic" again is refused with NOT_IN_SPEC by the engine

  Scenario: Rowan takes one lamp oil from the shop
    Given docks_shop has 3 lamp_oil
    When rowan takes lamp_oil
    Then docks_shop has 2 and rowan has 1

  Scenario: An item on another tile is out of reach
    Given docks_shop has 3 lamp_oil
    And rowan stands at 1,1 in docks_shop
    When Rowan types "take lamp_oil"
    Then the round refused Rowan's action with MISSING_ITEM
    And docks_shop's floor has lamp_oil at "2,0 3"

  Scenario Outline: A dropped item lies on the actor's tile, <with>
    Given docks_shop has 3 lamp_oil
    And rowan carries lamp_oil and stands at <tile> in docks_shop
    When Rowan types "drop lamp_oil"
    Then rowan's view shows lamp_oil at "<tile_counts>"

    Examples:
      | with                     | tile | tile_counts  |
      | on a tile with none      | 1,1  | 2,0 3, 1,1 1 |
      | added to the count there | 2,0  | 2,0 4        |

  Scenario: A move, a drop and a travel play again
    Given rowan's docks session with lamp_oil in hand
    When Rowan types "move 1,1"
    And Rowan types "drop lamp_oil"
    And Rowan types "move 2,0"
    And Rowan types "travel docks_street"
    Then rowan stands at 1,0 in docks_street, facing ne
    And docks_shop's floor has lamp_oil at "2,0 4, 1,1 1"
    And spook verify passes

  Scenario: Using an item with no use rule is refused, and the turn is kept
    Given harbormouse is claimed and holds 1 latch
    When harbormouse plays "use latch"
    Then harbormouse is refused with NOT_IN_SPEC
    And no round was spent and harbormouse still holds 1 latch

  Scenario Outline: A line naming nothing the player can act on reads like an unknown word
    Given a docks session
    When Harbormouse types "<line>"
    Then the line is refused with NOT_IN_SPEC and no round was written

    Examples:
      | line               |
      | strike bram        |
      | strike nobody      |
      | equip chock        |
      | equip zzz          |
      | take latch         |
      | use banana         |
      | drink              |
      | strike harbormouse |

  Scenario: Dropping an item you do not hold is refused
    Given docks_shop has 3 lamp_oil
    When rowan drops lamp_oil
    Then rowan is told MISSING_ITEM and still has no lamp_oil

  Scenario: Equipment in two slots applies at once, and the weapon's rule is picked before the accessory's
    Given harbormouse holds a poisoned_dagger as a weapon and a charm as an accessory, each with a strike rule
    When Harbormouse types "equip charm"
    Then the GM summary lists "actor_equipment harbormouse accessory"
    When Harbormouse types "equip poisoned_dagger"
    Then harbormouse's weapon slot is poisoned_dagger
    And harbormouse's accessory slot is charm
    When Harbormouse types "attack wren"
    Then wren's hp is 5
    When Harbormouse types "strike wren"
    Then wren's hp is 1
    When Harbormouse types "unequip poisoned_dagger"
    Then harbormouse's weapon slot is empty
    And harbormouse's accessory slot is charm
    When Harbormouse types "strike wren"
    Then wren's hp is 3
    And spook verify passes

  Scenario: Equipment takes the place of what was in its slot, and unequipping an item that is not there changes nothing
    Given harbormouse holds a poisoned_dagger and a latch, both weapons
    When Harbormouse types "equip latch"
    Then harbormouse's weapon slot is latch
    When Harbormouse types "equip poisoned_dagger"
    Then harbormouse's weapon slot is poisoned_dagger
    When Harbormouse types "unequip latch"
    Then harbormouse's weapon slot is poisoned_dagger

  Scenario: An item without a slot is not equipment
    Given a docks session
    When Harbormouse types "equip tonic"
    Then it is refused with NOT_EQUIPMENT and harbormouse's weapon slot is empty

  Scenario: Equipment must be held to be equipped
    Given a latch lies where harbormouse stands
    When Harbormouse types "equip latch"
    Then it is refused with MISSING_ITEM and harbormouse's weapon slot is empty

  Scenario: Attack uses the equipped item's rule
    Given harbormouse has poisoned_dagger equipped
    When harbormouse attacks wren
    Then wren's hp is 5

  Scenario: Bare hands fall back
    Given harbormouse has nothing equipped
    When harbormouse attacks wren
    Then wren's hp is 7

  Scenario: An equipped item's rule wins for any verb
    Given harbormouse has a poisoned_dagger with a strike rule equipped
    When Harbormouse types "strike wren"
    Then wren's hp is 4

  Scenario: Dropping an equipped item empties its slot
    Given harbormouse has poisoned_dagger equipped
    When harbormouse drops poisoned_dagger
    Then harbormouse's weapon slot empties in the same round

  Scenario: A save is an outcome, not a refusal
    Given wren saves against the poison with a seeded Constitution roll of 15 vs 12
    When harbormouse hits a claimed wren with poisoned_dagger
    Then wren loses 3 hp, is not poisoned and sees "The poison burns, then fades."
    And wren is told she saved
    And spook verify reproduces both rolls
