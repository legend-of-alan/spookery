Feature: The world file sets how game time runs

  A pack with no world/world.yaml runs on the default time settings. An idle round plays once
  300 real seconds pass with no player present, each idle round writes 60 ticks, and a long
  absence catches up at most 12 rounds.

  Scenario: A pack with no world/world.yaml uses the default time settings
    Given a pack made by spook new, which has no world file
    When the host runs with no player present for 300 real seconds
    Then 12 idle rounds have played and written 60 ticks each
