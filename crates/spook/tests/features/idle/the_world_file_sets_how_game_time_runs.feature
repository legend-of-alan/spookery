Feature: The world file sets how game time runs

  The time block in world/world.yaml sets how many real seconds pass with no player present
  before idle rounds play, and how many ticks each idle round writes. Here both differ from
  their defaults of 300 seconds and 60 ticks. The docks save was last played long ago, so when
  the wait ends the host catches up 12 idle rounds at once.

  Scenario: Idle rounds play at the pace and write the ticks that world/world.yaml sets
    Given world/world.yaml sets an idle round every 60 real seconds, each writing 30 ticks
    When the host runs with no player present for 60 real seconds
    Then 12 idle rounds have played and written 30 ticks each
