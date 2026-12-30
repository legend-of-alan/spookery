Feature: The lane ends the story

  Scenario: A scripted session reaches the lane in the round it travels, hears the ending, and spook verify passes
    When the lane script is played with a GM in the session
    Then Harbormouse reaches the lane in the round of the travel and hears the ending
    And spook verify passes
