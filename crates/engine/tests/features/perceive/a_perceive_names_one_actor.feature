Feature: A perceive names one actor

  Scenario: A perceive of the GM's own view is refused and writes nothing
    When the GM's own view is perceived
    Then the perceive is refused UNSCOPED_PERCEIVE
    And no pack file changed
