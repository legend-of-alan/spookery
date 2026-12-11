Feature: Status and verify read the pack between writes

  The writer holds state/.pack.lock while it has the pack open, and
  state/.pack.rw.lock only while a write publishes. Status and verify hold a
  shared lock on state/.pack.rw.lock while they read, so they wait out a write
  in progress, and a trim, which runs inside a checkpoint's write, never runs
  during one. The steps redo the write by hand: holding the write guard, they
  put the files back as they stood halfway through, start the reader, then end
  the write.

  Scenario Outline: <reader> during a commit sees a whole round
    Given the writer holds a docks pack
    When <reader> reads while the writer is halfway through appending a round
    Then <reader> <reports> the round the writer committed

    Examples:
      | reader       | reports |
      | status       | prints  |
      | verify       | reports |
      | quick verify | reports |

  Scenario Outline: <reader> during a checkpoint sees a matching set
    Given the writer holds a docks pack that checkpoints every round
    When <reader> reads while the writer is halfway through publishing a checkpoint
    Then <reader> <reports> the round the writer committed

    Examples:
      | reader       | reports |
      | status       | prints  |
      | verify       | reports |
      | quick verify | reports |
