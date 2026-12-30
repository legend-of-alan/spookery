Feature: The AI GM plays through model failures

  Scenario: The AI GM with an extra argument is a usage error
    Given a docks session
    When the operator runs ai-gm with an extra argument
    Then the command exits 2
    And stderr shows usage
    And stdout is empty
    And nothing was dialed

  Scenario: spook ai-gm with nothing listening leaves the pack
    Given a docks session
    When the operator runs ai-gm with nothing listening
    Then the command exits 1
    And the pack bytes are unchanged

  Scenario Outline: A missing model setting does not dial
    Given a docks session
    When the operator runs ai-gm without "<name>"
    Then the command exits 1
    And stderr names "<name>" as unset
    And stdout is empty
    And the listener accepted no connection

    Examples:
      | name           |
      | SPOOK_GM_KEY   |
      | SPOOK_GM_URL   |
      | SPOOK_GM_MODEL |

  Scenario: A hung model call times out and the session keeps going
    When a hung model call meets a queued player line
    Then the queued line ran in one round
    And the AI GM is still connected

  Scenario: A model that answers 500 once is retried and its speech lands
    When a model answers 500 once and then speaks
    Then the model's say landed
    And the queued line ran in one round

  Scenario: A model that answers 401 drops its say and shows the provider's error
    When a model answers 401
    Then the model's say did not land
    And the queued line ran in one round
    And the error line shows the provider's text without the key

  Scenario: A model that answers with a redirect drops its say, names the status and is not followed
    When a model answers with a redirect
    Then the model's say did not land
    And the queued line ran in one round
    And the error line reads "model call returned 307"
    And the redirect's path got no request

  Scenario: Speech leaves world time alone
    Given a docks session with the scripted AI GM and a claimed PC
    And a scripted model that says "evening" to the session
    When the player says hello
    Then the tape contains the text "evening"
    When the player says "bye"
    Then the tape contains the text "bye"
    And world_time is 1080
    When a heartbeat passes
    Then rowan has run no verb

  Scenario: Travel still runs in one round after a model transport error
    Given a docks session with the scripted AI GM and a claimed PC
    And a scripted model whose first call fails in transport
    When the player says "evening" and the model is called
    And the player travels to Docks Street
    Then one round ran
    And Rowan is in docks_street

  Scenario: The rolls are narrated without another round
    Given a docks session with the scripted AI GM and a claimed PC
    And a scripted model that says the roll lands once the round has run
    When the player tries exert
    Then one round ran
    And the tape contains the text "the roll lands"
    And the model narrated the rolls in a turn the round started
    And world time moved one round

  Scenario: Through play and a stub model, speech plays no round, travel plays one, and the AI GM writes a span for each turn and model call
    When play and the AI GM and a stub run a speech turn, a travel's narration turn, and another speech turn
    Then the speech played no round
    And rowan is in docks_street
    And the travel played one round
    And the AI GM printed nothing to stdout
    And the span file holds a gm_turn span for each turn, each with a chat span inside and the world time it started at

  Scenario Outline: With an OTLP endpoint set to <endpoint>, the AI GM plays, exits 0 when the host stops, and <outcome>
    When play and the AI GM and a stub run a speech turn, a travel's narration turn, and another speech turn, with the OTLP endpoint set to <endpoint>
    Then the command exits 0
    And <outcome>

    Examples:
      | endpoint                       | outcome                                                                                          |
      | a stub collector               | the collector got the gm_turn and chat spans as protobuf, without their events                   |
      | a collector that never answers | the AI GM log holds one warning that the OTLP exporter shutdown failed                           |
      | a collector that redirects     | the AI GM did not follow the collector's redirect                                                |
      | a malformed URL                | the AI GM log holds one warning naming the OTLP endpoint but not its value, beside its span file |

  Scenario: A verb queued while the model answers a player's speech still runs in one round
    When a player queues travel while the model answers their say
    Then the queued line ran in one round

  Scenario: The AI GM dials the game port
    Given a docks session
    When the AI GM is pointed at a game port
    Then the AI GM dialed that address

  Scenario: The AI GM comes back after its connection drops and answers the player
    Given a docks session with the scripted AI GM behind a proxy that can drop, and a claimed PC
    And a scripted model that says "evening" to the session
    When the AI GM's connection drops
    And the player says hello
    Then the tape contains the text "evening"

  Scenario: The AI GM whose connection drops just after the player speaks reads what it missed and then takes one turn
    Given a docks session served in this process with the scripted AI GM behind a proxy that can drop, and a claimed PC
    When rowan says "evening"
    And 100 ms pass for the AI GM
    And the AI GM's connection drops while the proxy holds new connections
    And a heartbeat runs the player's "travel docks_street"
    And a heartbeat runs the player's "wait"
    And 1000 ms pass for the AI GM
    And the proxy lets the AI GM connect again
    And the model reads "evening" with no more time passing for the AI GM
    Then that observation's recent_rounds hold 1 round and no show_effects
    And that observation's newest round ran the player verbs "rowan travel"
    When the player then says "thanks"
    Then the model's turns were caused by "speech, speech"

  Scenario: The AI GM reads that older messages it missed were dropped
    Given a docks session served in this process with the scripted AI GM behind a proxy that can drop, and a claimed PC
    When the AI GM's connection drops while the proxy holds new connections
    And rowan says 300 lines of 8 bytes
    And the proxy lets the AI GM connect again
    Then the model's observation says older missed messages were dropped
