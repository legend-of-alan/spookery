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

  Scenario: Gear in two slots applies at once, and the rule of the slot the pack lists first is picked first
    Given harbormouse holds a poisoned_dagger for the hand and an oilskin for the body, each with a strike rule
    When Harbormouse types "equip oilskin"
    Then the GM summary lists "actor_equipped harbormouse body"
    When Harbormouse types "equip poisoned_dagger"
    Then harbormouse's hand slot is poisoned_dagger
    And harbormouse's body slot is oilskin
    When Harbormouse types "attack wren"
    Then wren's hp is 5
    When Harbormouse types "strike wren"
    Then wren's hp is 1
    When Harbormouse types "unequip poisoned_dagger"
    Then harbormouse's hand slot is empty
    And harbormouse's body slot is oilskin
    When Harbormouse types "strike wren"
    Then wren's hp is 0
    And spook verify passes

  Scenario: Gear takes the place of what was in its slot, and unequipping gear that is not there changes nothing
    Given harbormouse holds a poisoned_dagger and a latch, both for the hand
    When Harbormouse types "equip latch"
    Then harbormouse's hand slot is latch
    When Harbormouse types "equip poisoned_dagger"
    Then harbormouse's hand slot is poisoned_dagger
    When Harbormouse types "unequip latch"
    Then harbormouse's hand slot is poisoned_dagger

  Scenario: An item without a slot is not gear
    Given a docks session
    When Harbormouse types "equip tonic"
    Then it is refused with NOT_GEAR and harbormouse's hand slot is empty

  Scenario: Gear must be held to be equipped
    Given a latch lies where harbormouse stands
    When Harbormouse types "equip latch"
    Then it is refused with MISSING_ITEM and harbormouse's hand slot is empty

  Scenario: Attack uses the equipped gear's rule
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

  Scenario: Dropping equipped gear empties its slot
    Given harbormouse has poisoned_dagger equipped
    When harbormouse drops poisoned_dagger
    Then harbormouse's hand slot empties in the same round

  Scenario: A save is an outcome, not a refusal
    Given wren saves against the poison with a seeded Constitution roll of 15 vs 12
    When harbormouse hits a claimed wren with poisoned_dagger
    Then wren loses 3 hp, is not poisoned and sees "The poison burns, then fades."
    And wren is told she saved
    And spook verify reproduces both rolls
