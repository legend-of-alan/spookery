Feature: Coding agents reach the GM seat

  Scenario: A coding agent calls the seat tools over loopback HTTP
    Given a docks table
    When a coding agent calls the GM tools over loopback HTTP
    Then world time moved forward

  Scenario: An open HTTP address is refused before the pack opens
    Given a docks table
    When the operator runs with an open MCP HTTP address
    Then the command exits 1
    And stderr is NOT_IN_SPEC
    And stdout is empty
    And the pack bytes are unchanged

  Scenario: A public Origin does not take the GM seat
    Given a docks table
    When an HTTP request arrives with a public Origin
    Then the response is forbidden
    And a GM hello still holds the seat

  Scenario: A second HTTP GM opens an MCP session but is refused at its event stream
    Given a docks table
    When a GM holds the seat over HTTP
    And an agent opens an MCP session
    Then the MCP session opened
    When that MCP session opens its event stream
    Then the event stream is refused with "SESSION_FULL"
    And the GM over HTTP can still call status
    When the GM over HTTP leaves
    Then a GM can connect over HTTP

  Scenario: An MCP session with no event stream holds no seat
    Given a docks table
    When an agent opens an MCP session
    Then that MCP session's status call is refused with "NOT_IN_SPEC"
    And a GM can connect over HTTP

  Scenario: A second event stream on the seated MCP session is refused
    Given a docks table
    When an agent opens an MCP session
    And that MCP session opens its event stream
    Then the event stream opens with the hello
    When that MCP session opens its event stream
    Then the event stream is refused with "SESSION_FULL"
    And that MCP session's status call is answered

  Scenario: The tools are the GM commands
    Given a docks table
    When a GM holds the seat over HTTP
    And the GM lists the tools
    Then the tools are the GM commands, and each input schema names these fields
      | tool     | fields                                                | required           |
      | status   |                                                       |                    |
      | perceive | as                                                    | as                 |
      | queue    | id round_index actor verb target to rationale_code    | actor verb         |
      | say      | to text as                                            | text               |
      | commit   | include_round session                                 | include_round      |
      | release  |                                                       |                    |
    And a queue call with "actor", "verb" and "to" is accepted

  Scenario: spook gm and a coding agent share one seat
    Given a docks table
    When a human GM connects on the game port
    And a coding agent tries to connect at that MCP endpoint
    Then the agent is told the session is full
    When the human GM leaves
    Then a coding agent can connect at that MCP endpoint

  Scenario: spook run serves /mcp without a flag
    Given a docks table
    When spook run listens with no MCP flag
    Then the reported MCP address serves /mcp

  Scenario: A request with an unknown MCP-Protocol-Version is refused
    Given a docks table
    When an HTTP request arrives with an unknown MCP-Protocol-Version
    Then the response status is 400

  Scenario: A request with the negotiated MCP-Protocol-Version is accepted
    Given a docks table
    When an HTTP request arrives with the negotiated MCP-Protocol-Version
    Then the response is accepted

  Scenario Outline: A Host other than 127.0.0.1 does not take the GM seat
    Given a docks table
    When an HTTP request arrives with Host <host>
    Then the response is forbidden
    And a GM hello still holds the seat

    Examples:
      | host         |
      | localhost    |
      | evil.example |

  Scenario: A Host of 127.0.0.1 is accepted
    Given a docks table
    When an HTTP request arrives with Host 127.0.0.1
    Then the response is accepted

  Scenario: An HTTP agent's say reaches the player and the tape, and an unknown tool is refused
    Given a docks table with a seated player and an open MCP endpoint
    When a coding agent says good evening over HTTP
    Then the player saw speech from the GM
    And the tape from is gm
    When the agent calls an unknown tool over HTTP
    Then the unknown tool call was refused SCHEMA and the save is unchanged
