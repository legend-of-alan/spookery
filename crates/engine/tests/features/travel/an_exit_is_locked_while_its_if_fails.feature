Feature: An exit is locked while its if fails

  Scenario: The stairs open to whoever holds the key, for as long as they hold it
    Given Mira stands in the shop holding brass_key
    Then the stairs are open to Mira and locked to Aldric
    When Mira drops brass_key
    Then the GM's travel for Mira up the stairs is refused NO_EXIT at once
    When Mira takes brass_key
    And Mira travels stairs
    Then mira is in "Mira's Rooms"

  Scenario Outline: The GM's scopes show a world flag's lock as it stands, with <conds> in the if
    Given the stairs need <conds>
    Then the area scope and the world scope show the shop with the exits "docks_shop.docks_street, <barred>"
    When Aldric unbars the stairs
    Then the area scope and the world scope show the shop with the exits "docks_shop.docks_street, <unbarred>"
    When Aldric bars the stairs
    Then the area scope and the world scope show the shop with the exits "docks_shop.docks_street, <barred>"

    Examples:
      | conds                                                  | barred        | unbarred      |
      | any of the actor's brass_key and the unbarred flag     | stairs locked | stairs        |
      | any of the unbarred flag and the actor's brass_key     | stairs locked | stairs        |
      | not all of the actor's brass_key and the unbarred flag | stairs        | stairs locked |
      | not all of the unbarred flag and the actor's brass_key | stairs        | stairs locked |
