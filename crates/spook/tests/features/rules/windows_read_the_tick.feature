Feature: Cycle and act windows read the tick

  Scenario Outline: A cycle window reads the tick within the named cycle
    Given world/world.yaml sets cycle <cycle> to <length>
    And briar restocks on cycle <cycle> from <from> to <to>
    When an empty round lands at tick <tick> with briar in the shop
    Then docks_shop holds <oil> lamp_oil

    Examples:
      | cycle | length | from | to  | tick | oil |
      | day   | 1440   | 480  | 960 | 500  | 8   |
      | day   | 1440   | 480  | 960 | 1920 | 8   |
      | day   | 1440   | 480  | 960 | 2400 | 4   |
      | tide  | 144    | 0    | 36  | 160  | 8   |
      | tide  | 144    | 0    | 36  | 180  | 4   |
      | tide  | 144    | 120  | 24  | 130  | 8   |
      | tide  | 144    | 120  | 24  | 154  | 8   |

  Scenario Outline: Only a round that crosses the end of the 1440-tick idle or 60-tick live window gives that window's acts back
    Given every actor has used its <window> acts at tick <start>
    When a round with rowan present runs
    Then the round ends at tick <end> and every actor's <window> acts this window are <acts>

    Examples:
      | window | start | end  | acts |
      | idle   | 716   | 721  | 3    |
      | idle   | 1436  | 1441 | 0    |
      | live   | 28    | 33   | 6    |
      | live   | 38    | 43   | 6    |
      | live   | 56    | 61   | 0    |

  Scenario Outline: An NPC's habit runs in a live round only while the NPC has fewer than 6 live acts
    Given mira has used <used> live acts at tick 500
    When a round with rowan present runs
    Then docks_shop holds <oil> lamp_oil

    Examples:
      | used | oil |
      | 5    | 8   |
      | 6    | 4   |
