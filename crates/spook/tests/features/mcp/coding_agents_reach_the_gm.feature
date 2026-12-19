Feature: Coding agents reach the GM

  Scenario: A coding agent calls the GM tools over loopback HTTP
    Given a docks session
    When a coding agent calls the GM tools over loopback HTTP
    Then world time moved forward

  Scenario: An open HTTP address is refused before the pack opens
    Given a docks session
    When the operator runs with an open MCP HTTP address
    Then the command exits 1
    And stderr is NOT_IN_SPEC
    And stdout is empty
    And the pack bytes are unchanged

  Scenario: A second HTTP GM opens an MCP session but is refused at its event stream
    Given a docks session
    When a GM holds the claim over HTTP
    And an agent opens an MCP session
    Then the MCP session opened
    When that MCP session opens its event stream
    Then the event stream is refused with "GM_TAKEN"
    And the GM over HTTP can still call status
    When the GM over HTTP releases its claim and leaves
    Then a GM can connect over HTTP

  Scenario: An MCP session with no event stream holds no claim
    Given a docks session
    When an agent opens an MCP session
    Then that MCP session's status call is refused with "NOT_IN_SPEC"
    And a GM can connect over HTTP

  Scenario: A second event stream on the MCP session holding the claim is refused
    Given a docks session
    When an agent opens an MCP session
    And that MCP session opens its event stream
    Then the event stream opens with the hello
    When that MCP session opens its event stream
    Then the event stream is refused with "GM_TAKEN"
    And that MCP session's status call is answered

  Scenario: The tools are the GM commands
    Given a docks session
    When a GM holds the claim over HTTP
    And the GM lists the tools
    Then the tools are the GM commands, and each input schema names these fields
      | tool     | fields                                                | required           |
      | status   |                                                       |                    |
      | perceive | as                                                    | as                 |
      | queue    | id round_index actor verb target to rationale_code    | actor verb         |
      | say      | to text as                                            | text               |
      | commit   | include_round session                                 | include_round      |
      | release  |                                                       |                    |
      | claim    | token last_seq                                        | token              |
    And a queue call with "actor", "verb" and "to" is accepted

  Scenario: A GM on /mcp comes back with its token, and an MCP session that opened while it was away is closed
    Given a docks session with a claimed PC and an open MCP endpoint
    When a GM holds the claim over HTTP and reads the token in its hello
    And rowan says "first"
    And the GM's MCP session ends
    And rowan says "second"
    And an agent opens an MCP session
    And that MCP session opens its event stream
    Then the event stream opens with a hello that carries no token
    When the GM opens a new MCP session and claims with its token
    Then the claim result lists the says "first" and "second", then status
    And the agent's MCP session is gone

  Scenario: An MCP session that opened while the GM was away is closed when the reconnect window runs out
    Given a docks session with a claimed PC and an open MCP endpoint, served in this process
    When a GM holds the claim over HTTP and reads the token in its hello
    And the GM's MCP session ends
    And an agent opens an MCP session
    And that MCP session opens its event stream
    And 310 seconds pass on the host's clock
    Then the agent's MCP session is gone

  Scenario: spook gm and a coding agent share the GM role
    Given a docks session
    When a human GM connects on the game port
    And a coding agent tries to connect at that MCP endpoint
    Then the event stream is refused with "GM_TAKEN"
    When the human GM leaves
    Then a coding agent can connect at that MCP endpoint

  Scenario: spook run serves /mcp without a flag
    Given a docks session
    When spook run listens with no MCP flag
    Then the reported MCP address serves /mcp

  Scenario: A request with an unknown MCP-Protocol-Version is refused
    Given a docks session
    When an HTTP request arrives with an unknown MCP-Protocol-Version
    Then the response status is 400

  Scenario: A request with the negotiated MCP-Protocol-Version is accepted
    Given a docks session
    When an HTTP request arrives with the negotiated MCP-Protocol-Version
    Then the response is accepted

  Scenario Outline: A public Origin or a Host other than 127.0.0.1 does not take the GM role
    Given a docks session
    When an HTTP request arrives with <header> <value>
    Then the response is forbidden
    And a GM hello still holds the claim

    Examples:
      | header | value                |
      | Origin | https://evil.example |
      | Host   | localhost            |
      | Host   | evil.example         |

  Scenario: A Host of 127.0.0.1 is accepted
    Given a docks session
    When an HTTP request arrives with Host 127.0.0.1
    Then the response is accepted

  Scenario: An HTTP agent's say reaches the player and the tape, and an unknown tool is refused
    Given a docks session with a claimed PC and an open MCP endpoint
    When a coding agent says good evening over HTTP
    Then the player saw speech from the GM
    And the tape from is gm
    When the agent calls an unknown tool over HTTP
    Then the unknown tool call was refused SCHEMA and the save is unchanged
