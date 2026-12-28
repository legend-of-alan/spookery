Feature: A filtered query keeps only the entities that pass

  Scenario Outline: A meter query filtered by <filter> lists <entity ids> and contains <kept> but not <dropped>
    Given the docks pack, where the seven actors hold a control type, harbormouse holds an item, and all seven and the Docks Shop hold meters
    Then the meter holders that pass <filter> are "<entity ids>"
    And the meter query filtered by <filter> contains <kept> but not <dropped>

    Examples:
      | filter                             | entity ids                                    | kept            | dropped         |
      | With<ControlType>                  | aldric bram briar harbormouse mira rowan wren | rowan           | area:docks_shop |
      | Without<ControlType>               | area:docks_shop                               | area:docks_shop | rowan           |
      | With<Item>                         | harbormouse                                   | harbormouse     | rowan           |
      | (With<ControlType>, Without<Item>) | aldric bram briar mira rowan wren             | rowan           | harbormouse     |
