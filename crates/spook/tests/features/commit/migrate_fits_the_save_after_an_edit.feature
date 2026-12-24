Feature: Migrate fits the save after an edit

  Scenario: A pack file byte change writes nothing
    Given a docks session
    When a pack file gains a byte
    And the operator tries a round
    Then the command exits 1
    And the round writes nothing

  Scenario: Two migrates bump state_rev
    Given a docks session
    When the operator migrates twice
    Then state_rev is 2
    And world_time is 1080
    And round index is 0

  Scenario: Migrate before round 1 builds the save again and keeps only its header's hand edits
    Given a docks session
    When the save is hand edited and a pack file gains a byte
    And the pack adds meter "stamina" with base 6
    And the operator runs migrate
    Then the command exits 0
    And stdout is empty
    And stderr is empty
    And migrate keeps the header's hand edits and discards the others
    When the operator runs spook check
    Then the command exits 0
    And spook verify passes
    And every actor reads "stamina" at 6 with a row at 6

  Scenario Outline: A shipped save is its pack spawned
    When the operator migrates a copy of <pack>
    Then the save changes only its seed and state_rev

    Examples:
      | pack                           |
      | packs/demo-d20                 |
      | tests/packs/docks              |
      | crates/spook/templates/starter |

  Scenario: A schema failure writes nothing
    Given a docks session
    When the save is replaced with a broken document
    And the operator runs migrate
    Then the command exits 1
    And stderr is SCHEMA
    And the pack bytes are unchanged

  Scenario Outline: An edit to <file> after a committed round is refused
    Given a docks session
    And one round has committed
    When the pack file <file> gains a byte
    And the operator tries a round
    Then the command exits 1
    And stderr names PACK_REV_MISMATCH
    And the round writes nothing

    Examples:
      | file              |
      | pack.yaml         |
      | world/map.yaml    |
      | cast/mira.yaml      |
      | rules/verbs.yaml  |
      | story/ending.yaml |

  Scenario: A swapped asset needs no migrate
    Given a docks session
    And one round has committed
    When a place's scene is swapped for another
    And the operator tries a round
    Then the command exits 0
    And save.yaml keeps its pack_rev
    And spook verify passes

  Scenario: Check and run agree on an edit after a round
    Given a docks session
    And one round has committed
    When a pack file gains a byte
    Then spook check reports PACK_REV_MISMATCH
    And the host refuses to start with PACK_REV_MISMATCH

  Scenario: A pack file edit after a migrate is refused
    Given a docks session
    When a pack file gains a byte
    And the operator runs migrate
    And the operator tries a round
    Then the command exits 0
    When a pack file gains a byte
    And the operator tries a round
    Then the command exits 1
    And stderr names PACK_REV_MISMATCH
    And the round writes nothing

  Scenario: A second pack file edit in one open bundle migrates
    Given a docks session
    And one round has committed
    When a pack file gains a byte
    And the operator runs migrate
    And the operator tries a round
    And a pack file gains a byte
    And the pack adds meter "stamina" with base 6
    And the operator runs migrate
    Then the command exits 0
    When the operator runs spook check
    Then the command exits 0
    And spook verify passes
    And every actor reads "stamina" at 6 with a row at 6
    When the operator tries a round
    Then the command exits 0
    And spook verify passes

  Scenario: Verify replays a migrate from before a later pack file edit
    Given a docks session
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
    Given a docks session
    And checkpoints are taken every 2 rounds
    When the operator plays 2 rounds
    And the shop's lamp oil is hand edited to 2
    And the operator runs migrate
    Then the command exits 0
    And the shop has 2 lamp oil
    And spook verify passes
    When the operator runs quick verify
    Then the command exits 0
    When the session is opened again
    Then the shop has 2 lamp oil
    When the operator tries a round
    Then the command exits 0
    And the shop has 2 lamp oil
    And spook verify passes

  Scenario: A save a crash left before migrate restored it passes verify and heals on the next start
    Given a docks session
    And checkpoints are taken every 2 rounds
    When the operator plays 2 rounds
    And the shop's lamp oil is hand edited to 2
    And the operator runs migrate
    And a crash left the hand edited save in place of the checkpoint
    Then spook verify passes
    And spook verify --quick passes
    When the operator tries a round
    Then the command exits 0
    And the save hash matches the latest checkpoint
    And the shop has 2 lamp oil
    And spook verify passes

  Scenario: Verify reports a hand edit made after migrate
    Given a docks session
    And checkpoints are taken every 2 rounds
    When the operator plays 2 rounds
    And a pack file gains a byte
    And the operator runs migrate
    And the shop's lamp oil is hand edited to 2
    And the operator runs verify
    Then the command exits 1
    And stderr names the first differing save line

  Scenario: A hand edit behind the journal tip is refused
    Given a docks session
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

  Scenario: A hand edit after a round with no checkpoint is refused
    Given a docks session
    And one round has committed
    When the shop's lamp oil is hand edited to 2
    And the operator runs migrate
    Then the command exits 1
    And stderr names JOURNAL_DIVERGED
    And the pack bytes are unchanged

  Scenario: Migrate keeps the rounds of a save whose journal was deleted
    Given a docks session
    And checkpoints are taken every 1 rounds
    When the operator plays 3 rounds
    And the journal is deleted
    And the operator runs migrate
    Then the command exits 0
    And the save changes only its seed and state_rev

  Scenario: Migrate drops a stale meter on a path
    Given a docks session
    And checkpoints are taken every 1 rounds
    And one round has committed
    When the save gives meters to path:stairs
    And the operator runs migrate
    Then the command exits 0
    And the save lists no meters on path:stairs
    And spook verify passes

  Scenario: A carried meter with no row is refused until migrate adds it
    Given a docks session
    And checkpoints are taken every 1 rounds
    And one round has committed
    When aldric's vigor row is taken off the save
    And the operator runs spook check
    Then the command exits 1
    And the report names "actor 'aldric' has no row for meter 'vigor'"
    When the operator runs migrate
    Then the command exits 0
    And aldric's vigor is at base 1 and offset 0
    And spook verify passes

  Scenario: A changed base reaches no entity that is already spawned
    Given a docks session
    And one round has committed
    When the pack sets vigor's base to 7
    And the operator runs migrate
    Then the command exits 0
    And rowan's vigor is at base 1 and offset 0
    And spook verify passes

  Scenario: Migrate after a round despawns a path the pack no longer defines
    Given a docks session
    When the save gives flag lit to path:mill_lane.gate_yard
    And one round has committed
    And the pack drops the path from mill_lane to gate_yard
    And the operator runs migrate
    Then the command exits 0
    And path:mill_lane.gate_yard is gone, with every row
    And spook verify passes

  Scenario: Migrate after a round despawns a place with items and meters, and leaves no row of it
    Given a docks session
    And checkpoints are taken every 1 rounds
    When the pack adds a store room with no path, a chock and a draught meter
    And the operator runs migrate
    And one round has committed
    And the pack drops the place store_room and its paths
    And the operator runs migrate
    Then the command exits 0
    And place:store_room is gone, with every row
    And spook verify passes

  Scenario: Migrate after a round despawns an actor who holds a modifier, and leaves no row of it
    Given a docks session
    And checkpoints are taken every 1 rounds
    When the pack adds a porter in the shop who holds fatigue
    And one round has committed
    And the pack drops the porter
    And the operator runs migrate
    Then the command exits 0
    And porter is gone, with every row
    And spook verify passes

  Scenario: Migrate after a round despawns a visited place, the map leaves it out and help still answers
    Given a docks session
    And checkpoints are taken every 1 rounds
    When harbormouse walks to wheel_shed
    And harbormouse walks to gate_yard
    And the pack drops the place wheel_shed and its paths
    And the operator runs migrate
    Then the command exits 0
    And harbormouse's map and help answer, and the map leaves out wheel_shed

  Scenario: Migrate after a round is refused while an actor stands in a place the pack dropped
    Given a docks session
    And checkpoints are taken every 1 rounds
    When harbormouse walks to wheel_shed
    And the pack drops the place wheel_shed and its paths
    And the operator runs migrate
    Then the command exits 1
    And stderr is SCHEMA
    And the pack bytes are unchanged

  Scenario: Migrate rebuilds a missing save.yaml from the journal
    Given a docks session
    And checkpoints are taken every 2 rounds
    When the operator plays 3 rounds
    And a pack file gains a byte
    And save.yaml is removed
    And the operator runs migrate
    Then the command exits 0
    When the operator runs spook check
    Then the command exits 0
    And spook verify passes
    When the operator tries a round
    Then the command exits 0
