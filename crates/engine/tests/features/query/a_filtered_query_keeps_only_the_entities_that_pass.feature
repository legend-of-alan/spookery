Feature: A filtered query keeps only the entities that pass

  Scenario Outline: A meter query filtered by <filter> lists <entity ids>
    Given the docks pack, where the seven actors hold a control type, harbormouse and the Docks Shop hold items, and all eight hold meters
    Then the meter holders that pass <filter> are "<entity ids>"

    Examples:
      | filter                                 | entity ids                                     |
      | With<ControlType>                      | aldric bram briar harbormouse mira rowan wren  |
      | Without<ControlType>                   | place:docks_shop                               |
      | With<Item>                             | harbormouse place:docks_shop                   |
      | (With<ControlType>, Without<Item>)     | aldric bram briar mira rowan wren              |
