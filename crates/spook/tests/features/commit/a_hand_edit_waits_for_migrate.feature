Feature: A hand edit waits for migrate

  Scenario: A pack file byte change writes nothing
    Given a docks table
    When a pack file gains a byte
    And the operator tries a round
    Then the command exits 1
    And the round writes nothing

  Scenario: Two migrates bump state_rev
    Given a docks table
    When the operator migrates twice
    Then state_rev is 2
    And world_time is 1080
    And round index is 0
    And no round was played

  Scenario: Migrate before round 1 keeps the header's hand edits and rewrites pack_rev
    Given a docks table
    When the save is hand edited and a pack file gains a byte
    And the pack adds meter "stamina" with base 6
    And the operator runs migrate
    Then the command exits 0
    And stdout is empty
    And stderr is empty
    And migrate keeps the header's hand edits and discards the others
    When the operator runs spook check
    Then the check exits 0
    And spook verify passes
    And every actor reads "stamina" at 6 with a row at 6

  Scenario Outline: A shipped save is its pack spawned
    When the operator migrates a copy of <pack>
    Then the copy's save changes only its seed and state_rev

    Examples:
      | pack                           |
      | packs/demo-d20                 |
      | tests/packs/docks              |
      | crates/spook/templates/starter |

  Scenario: A schema failure writes nothing
    Given a docks table
    When the save is replaced with a broken document
    And the operator runs migrate
    Then the command exits 1
    And stderr is SCHEMA
    And the pack bytes are unchanged

  Scenario: A pack file edit after a committed round is refused
    Given a docks table
    And one round has committed
    When a pack file gains a byte
    And the operator tries a round
    Then the command exits 1
    And stderr names PACK_REV_MISMATCH
    And the round writes nothing

  Scenario: Check and run agree on an edit after a round
    Given a docks table
    And one round has committed
    When a pack file gains a byte
    Then spook check reports PACK_REV_MISMATCH
    And the host refuses to start with PACK_REV_MISMATCH

  Scenario: Migrate after rounds lets the next round run
    Given a docks table
    And one round has committed
    When a pack file gains a byte
    And the pack adds meter "stamina" with base 6
    And the operator runs migrate
    Then the command exits 0
    When the operator runs spook check
    Then the check exits 0
    And spook verify passes
    And every actor reads "stamina" at 6 with a row at 6
    When the operator tries a round
    Then the command exits 0
    And spook verify passes

  Scenario: A pack file edit after a migrate is refused
    Given a docks table
    When a pack file gains a byte
    And the operator runs migrate
    And the operator tries a round
    Then the command exits 0
    When a pack file gains a byte
    And the operator tries a round
    Then the command exits 1
    And stderr names PACK_REV_MISMATCH
    And the round writes nothing

  Scenario: A second pack file edit in one live bundle migrates
    Given a docks table
    And one round has committed
    When a pack file gains a byte
    And the operator runs migrate
    And the operator tries a round
    And a pack file gains a byte
    And the pack adds meter "stamina" with base 6
    And the operator runs migrate
    Then the command exits 0
    When the operator runs spook check
    Then the check exits 0
    And spook verify passes
    And every actor reads "stamina" at 6 with a row at 6
    When the operator tries a round
    Then the command exits 0
    And spook verify passes

  Scenario: Verify replays a migrate from before a later pack file edit
    Given a docks table
    And checkpoints are taken every 2 rounds
    When a pack file gains a byte
    And the operator runs migrate
    And the operator tries a round
    And the operator tries a round
    And a pack file gains a byte
    And the operator runs migrate
    And the operator tries a round
    Then the command exits 0
    And spook verify passes

  Scenario: Migrate keeps a hand edit at a checkpoint
    Given a docks table
    And checkpoints are taken every 2 rounds
    When the operator plays 2 rounds
    And the shop's lamp oil is hand edited to 2
    And the operator runs migrate
    Then the command exits 0
    And the shop has 2 lamp oil
    And verify trusts the operator edit at state_rev 3
    When the operator runs quick verify
    Then the command exits 0
    When the table is opened again
    Then the shop has 2 lamp oil
    When the operator tries a round
    Then the command exits 0
    And the shop has 2 lamp oil
    And spook verify passes

  Scenario: Migrate after round 1 keeps a hand edit at a checkpoint and the next round plays from it
    Given a docks table
    And checkpoints are taken every 1 rounds
    And one round has committed
    When the shop's lamp oil is hand edited to 2
    And the operator runs migrate
    Then the command exits 0
    And the shop has 2 lamp oil
    And spook verify passes
    When the operator tries a round
    Then the command exits 0
    And the shop has 2 lamp oil
    And spook verify passes

  Scenario: A hand edit behind the journal tip is refused
    Given a docks table
    And checkpoints are taken every 2 rounds
    When the operator plays 3 rounds
    And the shop's lamp oil is hand edited to 2
    And the operator runs migrate
    Then the command exits 1
    And stderr names HAND_EDIT
    And the pack bytes are unchanged
    When the operator runs spook check
    Then stderr names HAND_EDIT
    And the host refuses to start with HAND_EDIT

  Scenario: Migrate drops a stale meter on a path
    Given a docks table
    And checkpoints are taken every 1 rounds
    And one round has committed
    When the save gives meters to path:stairs
    And the operator runs migrate
    Then the command exits 0
    And the save lists no meters on path:stairs
    And spook verify passes

  Scenario: A carried meter with no row is refused until migrate adds it
    Given a docks table
    And checkpoints are taken every 1 rounds
    And one round has committed
    When aldric's vigor row is taken off the save
    And the operator runs spook check
    Then the check exits 1
    And the report says "actor 'aldric' has no row for meter 'vigor'"
    When the operator runs migrate
    Then the command exits 0
    And aldric's vigor is at base 1 and offset 0
    And spook verify passes

  Scenario: A changed base reaches no entity that is already spawned
    Given a docks table
    And one round has committed
    When the pack sets vigor's base to 7
    And the operator runs migrate
    Then the command exits 0
    And rowan's vigor is at base 1 and offset 0
    And spook verify passes

  Scenario: Migrate after a round despawns a path the pack no longer defines
    Given a docks table
    When the save gives flag lit to path:mill_lane.gate_yard
    And one round has committed
    And the pack drops the path from mill_lane to gate_yard
    And the operator runs migrate
    Then the command exits 0
    And the migrate record lists path:mill_lane.gate_yard under despawned
    And path:mill_lane.gate_yard is gone, with its flags
    And spook verify passes

  Scenario: Migrate after a round is refused while an actor stands in a place the pack dropped
    Given a docks table
    And checkpoints are taken every 1 rounds
    When wren's cast file puts them in loft
    And the operator runs migrate
    And one round has committed
    And the pack drops the loft
    And the operator runs migrate
    Then the command exits 1
    And stderr is SCHEMA
    And the pack bytes are unchanged
