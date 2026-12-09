Feature: A filtered query keeps only the entities that pass

  Scenario Outline: A meter query filtered by <filter> lists <entity ids> and contains <kept> but not <dropped>
    Given the docks pack, where the seven actors hold a control type, harbormouse and the Docks Shop hold items, and all eight hold meters
    Then the meter holders that pass <filter> are "<entity ids>"
    And the meter query filtered by <filter> contains <kept> but not <dropped>

    Examples:
      | filter                             | entity ids                                    | kept             | dropped          |
      | With<ControlType>                  | aldric bram briar harbormouse mira rowan wren | rowan            | place:docks_shop |
      | Without<ControlType>               | place:docks_shop                              | place:docks_shop | rowan            |
      | With<Item>                         | harbormouse place:docks_shop                  | harbormouse      | rowan            |
      | (With<ControlType>, Without<Item>) | aldric bram briar mira rowan wren             | rowan            | harbormouse      |
