# Protocol

This page is the wire a player client or a GM speaks to `spook run`. [Engine guarantees](engine-guarantees.md) says what the engine promises. Three things make up the wire:

- this page, whose examples are one live session of `tests/packs/docks`. No test checks them, so whoever edits the wire or the docks pack updates them by hand.
- the JSON Schema, [`client.json`](../crates/protocol/schema/client.json) for what a client sends and [`host.json`](../crates/protocol/schema/host.json) for what the host sends. A test fails when the schema `spookery-protocol` derives with its `schema` feature is not the published one.
- the recorded session, [`v18.jsonl`](../crates/protocol/sessions/v18.jsonl), a player and a GM recorded against version 18. The `compatibility-replay` CI job replays it against each build.

In the examples, Rowan is the player, in the shop, at game time 1080. A tick is game time. A round is one batch of intents.

## Connect

The game port is a WebSocket endpoint. A player opens `ws://127.0.0.1:<game>/player` and a GM opens `ws://127.0.0.1:<game>/gm`. The default game port is `127.0.0.1:9737`. The MCP endpoint, for a GM that speaks MCP, is streamable HTTP at `http://127.0.0.1:<mcp>/mcp`, on the game port plus one, so `9738` by default.

`--addr 127.0.0.1:0` asks the operating system for the game port, and then the MCP endpoint is a bind of its own. `--mcp-addr` sets the MCP address, port 0 included. Both binds are loopback. Any other address is refused before the pack opens. Once both are bound, and before the host serves, `spook run` prints one line on stdout with the two addresses:

<!-- example: listening -->
```json
{"kind":"listening","game":"127.0.0.1:58439","mcp":"127.0.0.1:58440"}
```

Both endpoints take `Host: 127.0.0.1` only, so `localhost` is 403. An `Origin`, when sent, is `http://127.0.0.1` on any port. Anything else is 403. There is no account and no connection secret.

## The envelope

Every message, the client's and the host's alike, is one JSON object in one WebSocket text message: `id`, `seq`, `reply_to` and a nested `payload`. A binary message is `SCHEMA`.

- `id` is the client's choice. The host copies it into `reply_to` on the one reply to that message.
- `seq` is set by the host on everything it sends but the hello, from one counter for the host. A message several connections get has the same `seq` on each. A connection's `seq`s only grow, but they skip the messages other connections got.
- A client's `payload` is a command `kind` and its `args`, an object that may be left out when the command takes none.
- The host's `payload` is tagged by `kind`.

<!-- example: player-claim -->
```json
{"id":"c1","payload":{"kind":"claim","args":{"actor":"rowan"}}}
```

<!-- example: player-claimed -->
```json
{"seq":1,"reply_to":"c1","payload":{"kind":"claimed","actor":"rowan","token":"<token>","round_index":0,"world_time":1080}}
```

## Hello

The host speaks first, with `version`, the `commands` this connection may send, and, on `/player`, `open`, the PCs nobody holds now, `taken`, the PCs held now, and `pc_names`, each of those PCs' name by id. On `/gm`, and on the `/mcp` event stream, it also carries `pack`, the menu, each cast entry's `control_type` (`npc` or `pc`), the place and cast prose, and `gm_brief`, the pack's tone, narrative style and story goal for the GM from `pack.yaml`, as written. A claim on an open PC is still refused with `SESSION_FULL` while three PCs are claimed. On a GM connection that takes the GM claim, `token` takes that claim back from a new connection, so treat it as a secret. Each is left out when empty. A player's commands are the host's own and then every verb the pack's rules name.

<!-- example: player-hello -->
```json
{"payload":{"kind":"hello","version":18,"commands":["claim","release","say","look","help","map","cancel","ask","chock","drop","exert","strike","take","travel","unwield","use","wait","wield"],"open":["harbormouse","rowan","wren"],"pc_names":{"harbormouse":"Harbormouse","rowan":"Rowan","wren":"Wren"}}}
```

<!-- example: gm-hello -->
```json
{"payload":{"kind":"hello","version":18,"commands":["status","perceive","queue","say","commit","release","claim"],"token":"<token>","pack":{"menu":[{"id":"leave_door_note","kind":"habit","target":"none"},{"id":"restock_lamp_oil","kind":"habit","target":"none"},{"id":"wait","kind":"verb","target":"none"},{"id":"travel","kind":"verb","target":"path"},{"id":"exert","kind":"verb","target":"none"},{"id":"strike","kind":"verb","target":"actor"},{"id":"take","kind":"verb","target":"item"},{"id":"drop","kind":"verb","target":"item"},{"id":"wield","kind":"verb","target":"item"},{"id":"unwield","kind":"verb","target":"none"}],"control_types":{"aldric":"npc","bram":"npc","briar":"npc","harbormouse":"pc","mira":"npc","rowan":"pc","wren":"pc"},"places":{"docks_shop":"The shop faces the water. Tins sit in a row. Oil is on the shelf.\n","docks_street":"The street runs between the shop and the rooms. The street is quiet.\n","gate_yard":"Wagon ruts cross the mud behind the street. A stick leans by the post. Briar stands in the ruts, and a mill cart sits across the lane.\n","loft":"A ladder leads to a dry loft above the yard.\n","mill_lane":"The lane runs past a small mill. Flour dusts the step.\n","mira_rooms":"A lamp burns in the room, past the shop's back stair.\n","wheel_shed":"The shed smells of grease. A nail by the door holds a wooden chock.\n"},"cast":{"aldric":"Aldric sweeps the shop and greets the dock hands.\n","bram":"Bram walks the night watch between the street and the shop.\n","briar":"Briar blocks the yard and does not step aside.\n","harbormouse":"Harbormouse walks the night street, sleeps in a coil of rope, and carries a bitter tonic.\n","mira":"Mira keeps the shop neat and the shelves stocked.\n","rowan":"Rowan keeps the shop and walks the street.\n","wren":"Wren mends nets on the street and keeps the tide chart in their head.\n"}}}}
```

One GM holds the GM claim at a time, on `/gm` or on `/mcp`. A second GM on `/gm` while a GM connection holds the claim gets one `refused` with `GM_TAKEN`, and the connection closes.

A GM connection that closes or is dropped leaves the GM claim held, like a player's claim, for the same reconnect window of five minutes. While it is away, no other GM can take the role, player verbs still wait for `commit`, and no round runs. A GM that connects meanwhile opens with a hello that has no `token`. It holds no claim, so its commands are `NOT_IN_SPEC`, and its `claim` with another token is `UNKNOWN_ID`. The returning GM opens a new connection and sends `claim` with `token` and `last_seq`, the last `seq` it read:

<!-- example: gm-claim-token -->
```json
{"id":"c1","payload":{"kind":"claim","args":{"token":"<token>","last_seq":32}}}
```

The GM claim moves to the new connection, and the host closes every other GM connection. The claim kept each `say` and `round` sent while the GM was away, and the GM gets those after `last_seq`, oldest first, then `status` as the reply, whose `is_missed_truncated` is `true` when a message after `last_seq` was dropped. `claim` with `actor`, or from the connection that holds the GM claim, is `SCHEMA`. A token the GM claim does not hold is `UNKNOWN_ID`, and so is the token of a GM claim that was released or whose window ran out. When the window runs out, the host also closes the GM connections that opened while the GM was away. The next GM to connect after that takes the claim under a new token.

## Commands

Each command reads `args` as one type, and the schema's `$defs` in `client.json` hold each type under the name below. A command a connection's hello did not list is `SCHEMA`, and so are arguments of the wrong shape or with a key the type does not name. Nothing is written for a refused command.

| Command | Role | `args` | Reply |
|---|---|---|---|
| `claim` | player | `ClaimArgs`: `actor`, or `token` and `last_seq` | `claimed`, then an `actor_view` |
| `claim` | GM | `TokenClaimArgs`: `token` and `last_seq` | the messages kept after `last_seq`, then `status`, with `is_missed_truncated` when older ones were dropped |
| `release` | both | `NoArgs` | `released` |
| `say` | both | `SayArgs`: `to` and `text`, and for the GM `as` | the sender's own `say` |
| `look` | player | `NoArgs` | `actor_view` |
| `help` | player | `NoArgs` | `help` |
| `map` | player | `NoArgs` | `map` |
| `cancel` | player | `NoArgs` | `queued` |
| a pack verb | player | `VerbArgs`: `target`, when the verb takes one | `queued` |
| `status` | GM | `NoArgs` | `status` |
| `perceive` | GM | `PerceiveArgs`: `scope` | `actor_view`, `place_view` or `world_view` |
| `queue` | GM | `QueueArgs`: `actor`, `verb`, `id`, `target`, `to`, `round_index`, `rationale_code` | `queued` |
| `commit` | GM | `CommitArgs`: `include_round`, `session` | a `round` for each round committed, then `committed` |

### claim and release

A player claims one PC, and the host holds three claims at most. A command other than `claim` before a claim is `CHOOSE_PC`. The hello already listed the open PCs:

<!-- example: player-choose-pc -->
```json
{"seq":4,"reply_to":"c1","payload":{"kind":"refused","code":"CHOOSE_PC"}}
```

`actor` names the PC by id or by name, ignoring case and outer spaces. A PC another claim holds is `PC_TAKEN`, a fourth claim is `SESSION_FULL`, a name two PCs share is `AMBIGUOUS_NAME`, and anything that names no live PC is `SCHEMA`. A refused claim leaves the connection up.

A connection that closes or is dropped leaves its PC held and present, so no other player can claim it, the GM cannot queue for it, and rounds still count it. The claim lasts until a `release`, until its connection stays gone past the reconnect window of five minutes, or until `spook run` stops. The host commits no round when it releases a claim. Presence is kept in memory and does not bump `state_rev`. The GM hears a `presence` whenever a claim starts or ends:

<!-- example: gm-presence -->
```json
{"seq":3,"payload":{"kind":"presence","actors_present":["rowan"]}}
```

`round_index` and `world_time` in `claimed` are the world's round and tick when it answers, so a client can show them before the next `round`. `token` in `claimed` takes the PC back from a new connection, so treat it as a secret. A held claim keeps the newest 256 messages sent to it. `claim` with `token` and `last_seq`, the last `seq` the old connection read, answers with `missed_messages`, the kept messages after `last_seq`, oldest first. A claim keeps no `actor_view` and no reply to a command its player sent, so the speech, texts and changes the player missed come back, then one current `actor_view`. A missing `last_seq` means 0. `is_missed_truncated` is `true` when a message after `last_seq` was dropped. The `actor_view` after it is current either way. A connection that held the claim before lets go of it and stays up. A released claim's token is `UNKNOWN_ID`, and so is the token of a claim the host released when its reconnect window ran out.

<!-- example: player-claim-token -->
```json
{"id":"c1","payload":{"kind":"claim","args":{"token":"<token>","last_seq":23}}}
```

<!-- example: player-claimed-token -->
```json
{"seq":23,"reply_to":"c1","payload":{"kind":"claimed","actor":"rowan","token":"<token>","round_index":2,"world_time":1090,"missed_messages":[{"seq":22,"payload":{"kind":"say","from":"gm","to":"session","text":"still there?"}}]}}
```

A new claim's `claimed` carries `scrollback` instead, the newest 20 lines of speech this PC heard before, oldest first.

A GM's `release` releases the GM claim before its reply, and its token takes nothing back. A later command on that connection is `NOT_IN_SPEC`. A dropped GM connection holds the GM claim for the reconnect window, as the hello section says. With no GM claim held, each player verb commits its own round.

### say

`to` names who hears it: `"session"`, `{"place": "<id>"}` or `{"actor": "<id>"}`. A player's say to an actor is read as one line, the actor then `text`, so `spook play` sends `say Mira Vell hi` (or `tell Mira Vell hi`, the same line) as `to` `{"actor": "Mira"}` and `text` `Vell hi`. The longest run of leading words that names an actor in sight, by id or name and ignoring case and outer spaces as a verb's target does, is who it is said to, and the rest is the text. A name two in sight share is `AMBIGUOUS_NAME`, with the same `detail` as a verb's target. A line that names nobody in sight is said to `"session"`, its text the whole line. `text` is at most 4096 characters. The host sets `from` from the connection: `player:<id>` or `gm`. A `from` in `args` is `SCHEMA`. The GM may add `as`, the bare id of an NPC, to speak as that NPC, and `from` is then `npc:<id>`. A `say` message carries `from_name`, the speaking PC's or NPC's name, and leaves it out when the GM speaks as itself. An `as` that names a PC, no actor or anything but a bare id is `SCHEMA`, and so is a player's `as`. A GM say with `as` and no `to` is heard where that NPC stands. Any other say without `to` is `SCHEMA`. A `place` say from a player or from the NPC in `as` must name where that speaker stands, or it is `SCHEMA`. A say puts one line of speech on the session tape and takes no round. Every claim that hears it gets one `say` under one `seq`, and the sender's copy is the reply. The GM's copy lists `recipients`, the claimed PCs who heard it, so an NPC is never in it.

<!-- example: player-say -->
```json
{"id":"c2","payload":{"kind":"say","args":{"to":"session","text":"evening"}}}
```

<!-- example: player-said -->
```json
{"seq":5,"reply_to":"c2","payload":{"kind":"say","from":"player:rowan","from_name":"Rowan","to":"session","text":"evening"}}
```

<!-- example: gm-heard -->
```json
{"seq":5,"payload":{"kind":"say","from":"player:rowan","from_name":"Rowan","to":"session","recipients":["rowan"],"text":"evening"}}
```

### Verbs

A pack verb is a command of its own, its target in `target`. The target is an id or a name the player sees, ignoring case and outer spaces. An exit answers to its path's id and name, and to the place it goes to, by id or name. A name that two things in sight share is refused `AMBIGUOUS_NAME` before it is queued, and `detail` is that name and every id that has it, `Briar: bram, briar`. With a GM claim held, the verb waits for `commit`. The reply is `queued`, and the GM gets the same `queued` under the same `seq`. `intent` is the queue id. With no GM claim held, the verb commits its own round, and the reply comes after that round is written.

<!-- example: player-exert -->
```json
{"id":"c3","payload":{"kind":"exert"}}
```

<!-- example: player-queued -->
```json
{"seq":9,"reply_to":"c3","payload":{"kind":"queued","intent":"150ad41608eafe8bfb76d88485e665c77021363782bbb8bc1f5eafb2345ac8b6","actor":"rowan","verb":"exert"}}
```

`cancel` is a verb too, and a busy player may send it. It drops the PC's own action under way when its rule says `cancellable`, with no refund, and the action never ends. A walk is never cancelled. With nothing to cancel, or an action whose rule does not allow it, `cancel` is refused `INELIGIBLE` and the action still lands.

A verb the host can judge at once is refused before it is queued. Here Rowan sent `travel` with `target` `stairs`, and `detail` is the pack's locked text:

<!-- example: player-no-exit -->
```json
{"seq":21,"reply_to":"c5","payload":{"kind":"refused","code":"NO_EXIT","detail":"The stair door is locked."}}
```

`look` takes no round and answers with a fresh `actor_view`. `help` and `map` take none either, and answer with data the client prints. `help` lists the player commands but `claim`, then each pack verb this PC can use here and now. Each command has its `id`, as the player types it, and a `target`: `none`, `actor`, `place`, `path` or `item`. `names` lists what the PC can name for it now, by the names the player reads: the exits from here, the actors or items it may name, or the places it visited. A cast member's or item's verb carries that `scope` id, and its name as its one name, so it reads as `ask Briar`, and it shows only while they are in sight. A verb whose `if` fails now is left out, but cost is not checked. The exits and the busy line are in the `actor_view`, not in `help`.

<!-- example: player-help -->
```json
{"seq":29,"reply_to":"c3","payload":{"kind":"help","commands":[
  {"id":"release","target":"none"},
  {"id":"say","target":"none"},
  {"id":"look","target":"none"},
  {"id":"help","target":"none"},
  {"id":"map","target":"none"},
  {"id":"cancel","target":"none"},
  {"id":"drop","target":"item","names":["Lamp oil"]},
  {"id":"exert","target":"none"},
  {"id":"strike","target":"actor","names":["Aldric"]},
  {"id":"take","target":"item","names":["Lamp oil"]},
  {"id":"travel","target":"path","names":["Docks Street","stairs"]},
  {"id":"unwield","target":"none"},
  {"id":"wait","target":"none"},
  {"id":"wield","target":"item","names":["Lamp oil"]}
]}}
```

`map` lists each place the PC's save says they visited, by `place` and `name`, with the exits they saw there when they last stood there at the end of a round. A hidden exit revealed since then shows only after they go back. Where each exit goes, its ticks and `locked` are read now.

<!-- example: player-map -->
```json
{"seq":30,"reply_to":"c4","payload":{"kind":"map","places":[{"place":"docks_shop","name":"Docks Shop","exits":[{"path":"docks_shop.docks_street","name":"Docks Street","place":"docks_street","place_name":"Docks Street","ticks":0,"locked":false},{"path":"stairs","name":"stairs","place":"mira_rooms","place_name":"Mira's Rooms","ticks":2,"locked":true}]}]}}
```

### status

The host's state for a GM. `world_time` is the game clock in ticks. `pack_rev` is the pack hash. A client that opened the pack on disk should compare it and leave on a mismatch. `last_round_at` is the save's stamp. `queued` lists the waiting intents. `actors` lists every actor that exists, PCs and NPCs, in id order, each with its `id` and the `place` it is in, or `path:<id>` while it walks that path. `waiting_on` lists the ids of the claimed PCs the round waits for, in `actors_present` order: each one that is not busy and has no verb queued. It is empty when every claimed PC has queued or is busy. The pack comes in the GM's hello, not in `status`.

<!-- example: gm-status -->
```json
{
  "seq": 6,
  "reply_to": "c1",
  "payload": {
    "kind": "status",
    "presence": {
      "players": 1,
      "actors_present": [
        "rowan"
      ]
    },
    "world_time": 1080,
    "round_index": 0,
    "state_rev": 0,
    "pack_rev": "blake2s:deb05343ba23df83363a359940146b8cb9dd3f5637043b6a512ce495dc0fd236",
    "last_round_at": "2026-01-01T00:00:00Z",
    "queued": [],
    "actors": [
      {
        "id": "aldric",
        "place": "docks_shop"
      },
      {
        "id": "bram",
        "place": "docks_street"
      },
      {
        "id": "briar",
        "place": "gate_yard"
      },
      {
        "id": "harbormouse",
        "place": "gate_yard"
      },
      {
        "id": "mira",
        "place": "mira_rooms"
      },
      {
        "id": "rowan",
        "place": "docks_shop"
      },
      {
        "id": "wren",
        "place": "docks_street"
      }
    ],
    "waiting_on": [
      "rowan"
    ]
  }
}
```

### perceive

`scope` names what the GM reads, and the reply follows it:

- `{"actor": "<id>"}` is the `actor_view` that actor would get. The id is a bare actor id, not `player:<id>` or `npc:<id>`.
- `{"place": "<id>"}` is a `place_view`: the place as it is, whatever the actors there can see. It has the place's `name`, its prose as `description`, the ids of the `actors` there with their `actor_names`, the `items` lying there, its `meters` when it has any that are not hidden, and its `gm_notes`, the staging only the GM reads, cut at 800 characters, when the place has some. `exits` holds every exit that exists, even one not yet revealed to any actor.
- `"world"` is a `world_view`: `world_meters`, without hidden ones, and `places`, every place that exists in id order, each with its `id`, `name` and every exit that exists. `actors` in `status` says who is where.

A missing `scope`, the actor `gm`, or an actor id that is not bare is `UNSCOPED_PERCEIVE`. An actor or place id that is not in the world is `UNKNOWN_ID`. An exit in a `place_view` or `world_view` has the `path`, `name`, `place`, `place_name` and `locked` of an `actor_view`'s exit. It has no `ticks`, since a path's ticks are read for the actor who walks it.

<!-- example: gm-perceive -->
```json
{"id":"p1","payload":{"kind":"perceive","args":{"scope":{"place":"docks_shop"}}}}
```

<!-- example: gm-place-scope -->
```json
{"seq":7,"reply_to":"p1","payload":{"kind":"place_view","place":"docks_shop","name":"Docks Shop","description":"The shop faces the water. Tins sit in a row. Oil is on the shelf.","exits":[{"path":"docks_shop.docks_street","name":"Docks Street","place":"docks_street","place_name":"Docks Street","locked":false},{"path":"stairs","name":"stairs","place":"mira_rooms","place_name":"Mira's Rooms","locked":true}],"actors":["aldric","rowan"],"actor_names":["Aldric","Rowan"],"items":[{"id":"lamp_oil","count":4,"name":"Lamp oil"}]}}
```

### queue

`actor` and `verb` are required. `id` becomes the queue id, and the host mints one when it is left out. An `id` already queued, or one a habit of the next round takes, is `SCHEMA`. A PC a player holds takes only that player's verbs, so the GM's verb for it is `ACTOR_MISMATCH`.

<!-- example: gm-queue -->
```json
{"id":"c2","payload":{"kind":"queue","args":{"actor":"aldric","verb":"wait","id":"gm-wait"}}}
```

<!-- example: gm-queued -->
```json
{"seq":8,"reply_to":"c2","payload":{"kind":"queued","intent":"gm-wait","actor":"aldric","verb":"wait"}}
```

### commit

`include_round: true` commits the queue in queue order as one round. `include_round: false` while a verb is queued is `NOT_IN_SPEC`, and the queue stays. An empty queue writes no round, unless every claimed PC is busy, and then the host fast-forwards. The GM's own `commit` always commits what is queued, even while `waiting_on` in `status` names a PC. Every claim gets one `round` for each round committed, and the GM's reply comes after them. `committed` covers every round the commit played.

<!-- example: gm-commit -->
```json
{"id":"c3","payload":{"kind":"commit","args":{"include_round":true}}}
```

<!-- example: gm-round -->
```json
{"seq":10,"payload":{"kind":"round","round_index":1,"world_time":1085}}
```

<!-- example: gm-committed -->
```json
{"seq":14,"reply_to":"c3","payload":{"kind":"committed","state_rev":1,"changed_keys":["actor_last_act_round aldric","actor_last_act_round mira","actor_last_act_round rowan","actor_live_acts_this_window aldric","actor_live_acts_this_window mira","actor_live_acts_this_window rowan","world_note note_mira_door"],"journal_path":"state/journal/bundle-0000.frames","rolls":[{"total":8,"success_at":0,"outcome":"success"}],"dice":["2d6 → 5, 2 = 7 + 1"]}}
```

`changed_keys` are the state keys the round changed, every one of them. Each is spelled `<kind>_<component> <id> <entry>`: the kind is `actor`, `place`, `path`, `story` or `world`, the world has no `<id>`, and a component an entity holds one of has no `<entry>`. So a meter is `actor_meter <actor> <id>` or `world_meter <id>`, a modifier is `actor_modifier <actor> <id>`, and a door opening is `path_flag <path> open`. The keys are:

- `actor_position`, `actor_busy`, `actor_wielded_item`, `actor_last_act_round`, `actor_idle_acts_this_window` and `actor_live_acts_this_window`, one per actor;
- `actor_flag`, `actor_meter`, `actor_modifier` and `actor_item`, under the flag, meter, modifier or item;
- `place_flag`, `place_meter` and `place_item`, under the flag, meter or item;
- `path_flag`, under `open`, the one flag a path carries;
- `story_flag` and `story_meter`;
- `world_flag`, `world_meter`, and `world_note` under the note's id.

`changed_keys` lists each key once, in the order the rounds first changed it. `state_rev` is the world's after the commit. `journal_path` is the last round's that wrote the journal, and null when no round wrote one. `rolls` holds each attempt's roll: its `total`, the `success_at` it was held to, and its `outcome`. `dice` holds one line for each number that rolled dice, an attempt's `total` among them, in the order rolled. Faces go to the GM only.

`show_effects` holds each text a rule's `show` effect sent to claimed players, once per round, in round order, with the claimed players who got it as `text` messages under `recipients`. The client decides how to present them. `refused` holds each verb a player or the GM queued that the rounds refused, with its `actor`, `verb`, `code` and, when the refusal names something, `detail`. A habit the engine picked is not listed. Both are left out when empty, like `dice`:

```json
"show_effects":[{"text":"Briar steps aside.","recipients":["harbormouse"]}],"refused":[{"actor":"harbormouse","verb":"strike","code":"NOT_IN_SPEC"}]
```

## Payloads

A client ignores a `kind` or a field it does not know. `host.json` gives every field.

| Kind | Who gets it | What it says |
|---|---|---|
| `hello` | the new connection | `version`, `commands`, `open`, `taken` |
| `claimed` | the claiming player | `actor`, `token`, `round_index`, `world_time`, and `scrollback` or `missed_messages` and `is_missed_truncated` |
| `released` | the releasing connection | the PC or GM claim is released |
| `presence` | the GM | `actors_present` after a claim starts or ends |
| `refused` | the sender | `code` and, when the refusal names something, `detail` |
| `queued` | the sender and the GM | `intent`, `actor`, `verb`, `target` |
| `say` | every claim that hears it | `from`, `from_name`, `to`, `text`, and for the GM `recipients` |
| `round` | every claim | `round_index` and `world_time` of one committed round |
| `attempt_outcome` | the player who rolled | `outcome`: `success`, `partial` or `miss` |
| `committed` | the GM | the reply to `commit`, over every round it played: `changed_keys`, `rolls`, `dice`, `show_effects` and `refused` |
| `status` | the GM | the reply to `status`, with `waiting_on`, the claimed PCs the round waits for |
| `actor_view` | a player, or the GM on `perceive` with an actor `scope` | what one actor can see |
| `place_view` | the GM | the reply to `perceive` with a place `scope`: `place`, `name`, `description`, `exits`, `actors`, `actor_names`, `items`, `meters` and `gm_notes` |
| `world_view` | the GM | the reply to `perceive` with the `world` `scope`: `world_meters` and `places` |
| `text` | a player | `text`: one text a rule shows that player |
| `changes` | a player | `viewer` and `changes`: the changes one round showed that player |
| `help` | the asking player | `commands`, each with `id`, `target`, `names` and `scope` |
| `map` | the asking player | `places`, each with `place`, `name` and `exits` |

### view

`viewer` is the bare actor id. `position` is where the viewer is, shaped like a `map` place: its `place`, the pack's `name` for it and the `exits` the viewer sees there. A walker's `position` is `path:<id>`, and its `name` is the path's. `actor_names` and each item's `name` are the pack's names, and `description` is the place prose. Each exit has the `path` of the path it walks, the `name` a player reads for it, and where it goes as `place` and `place_name`. `notes` are the notes left to the viewer and those lying in their place. Each note has its `id`, the actor ids it addresses as `to`, an optional `place`, and `text`. `items` lie in the viewer's place. `items_carried` are the items the viewer holds, and `wielded_item` is the one of them they wield. Each is left out when there is none. `meters` are the viewer's own, without hidden ones, and each has the pack's `name` when its row gives one. `world_meters` are the world's meters whose pack row says `hidden: false`, at their current values, so a player who comes back sees them. `position.exits` is left out when the place has none. `nearby` holds the places those exits go to that the viewer's `map` knows, each as a `map` place with the exits seen there, and is left out when there is none. `busy` says what keeps the viewer busy and until when, and is left out when they are free: `on the stairs until tick 1300` on a walk, `chanting until tick 1300` on any other timed action, read from its verb, and `recovering until tick 1300` in a cooldown. A busy player may still send a verb, and it is refused `BUSY`, except `cancel` (see [Verbs](#verbs)).

<!-- example: player-view -->
```json
{
  "seq": 2,
  "payload": {
    "kind": "actor_view",
    "viewer": "rowan",
    "position": {
      "place": "docks_shop",
      "name": "Docks Shop",
      "exits": [
        {
          "path": "docks_shop.docks_street",
          "name": "Docks Street",
          "place": "docks_street",
          "place_name": "Docks Street",
          "ticks": 0,
          "locked": false
        },
        {
          "path": "stairs",
          "name": "stairs",
          "place": "mira_rooms",
          "place_name": "Mira's Rooms",
          "ticks": 2,
          "locked": true
        }
      ]
    },
    "description": "The shop faces the water. Tins sit in a row. Oil is on the shelf.",
    "actor_names": [
      "Aldric",
      "Rowan"
    ],
    "visible_actors": [
      "aldric",
      "rowan"
    ],
    "notes": [],
    "items": [
      {
        "id": "lamp_oil",
        "count": 4,
        "name": "Lamp oil"
      }
    ],
    "meters": [
      {
        "id": "assassination_debt",
        "value": 2,
        "max": 6
      },
      {
        "id": "hp",
        "name": "Health",
        "value": 8,
        "max": 16
      },
      {
        "id": "might",
        "value": 1,
        "max": 45
      },
      {
        "id": "rest",
        "value": 3,
        "max": 5
      },
      {
        "id": "vigor",
        "value": 1,
        "max": 110
      }
    ],
    "habits": []
  }
}
```

### After a round

Each claimed PC's player gets, in order: the `round`, an `attempt_outcome` for each of their own rolls, a `refused` for each of their own intents the round refused, a fresh `actor_view`, a `text` for each text a rule shows them, and a last `changes` with every change that player may know. A player is told their own meter changes and the world's shown ones, not another actor's, even in the same place, and never a flag change. They are also told the items, place and wielded item of each actor in their place and the notes they may read. A modifier or busy change is not sent: neither has a wire value yet. An empty `changes` is not sent.

`changes` holds one object per change, in key order, not the order the round made them, and the client writes the sentence. `component` names what changed, as an open set: `meter`, `item`, `place`, `wielded_item` and `note` today, and a client ignores one it does not know. `entity` is whose it is as a rule's `of` names it: an actor id, `place:<id>`, `story:<id>` or `world`. `entity_name` is that actor's, place's or story's name, and is left out for the world. `entry` is which one of the entity's, such as the meter or item id, and is left out when the entity holds one, as with `place`. `entry_name` is the item's name for `item`, the meter's name for a `meter` whose row gives one, or for `place` the name of the place moved to, or for a walker the name of the exit toward the end they head for, and is left out otherwise. `before` and `after` are the values as JSON writes them: a number for a meter or an item count, text for a place or a wielded item and `true` for a note. Either is left out when there was none, as with a meter that did not read. When an item moves between an actor and a place, both counts are in `changes`, so `spook play` reads the take below as `You picked up the Lamp oil.` `spook play` words only meters, items and places, so a move reads like `Your place is now Docks Street.`, and prints nothing for the rest. An NPC's roll or refused habit sends no player message.

<!-- example: player-round -->
```json
{"seq":10,"payload":{"kind":"round","round_index":1,"world_time":1085}}
```

<!-- example: player-roll -->
```json
{"seq":11,"payload":{"kind":"attempt_outcome","outcome":"success"}}
```

<!-- example: player-changes -->
```json
{
  "seq": 19,
  "payload": {
    "kind": "changes",
    "viewer": "rowan",
    "changes": [
      {"component": "item", "entity": "rowan", "entity_name": "Rowan", "entry": "lamp_oil", "entry_name": "Lamp oil", "before": 0, "after": 1},
      {"component": "item", "entity": "place:docks_shop", "entity_name": "Docks Shop", "entry": "lamp_oil", "entry_name": "Lamp oil", "before": 4, "after": 3}
    ]
  }
}
```

## MCP

`/mcp` is a translator onto the GM commands. `tools/list` has one tool per GM command, named after it, in hello order, and each tool's input schema is its command's arguments. A `tools/call` is sent to the host as that command, the arguments as its `args` and the JSON-RPC id as its `id`. A tool that is not a GM command is `SCHEMA`.

<!-- example: mcp-call -->
```json
{"jsonrpc":"2.0","id":1,"method":"tools/call","params":{"name":"queue","arguments":{"actor":"aldric","verb":"wait","id":"mcp-wait"}}}
```

The result's `structuredContent` is `messages`: every message the host sent this GM since its last call, then every message the command sent it, in order, the reply last. A call from a session that does not hold the GM claim leaves the GM's messages for the GM's next call. `is_missed_truncated` is true when older messages from between calls were dropped, and left out otherwise. `status` reads them without doing anything else.

<!-- example: mcp-result -->
```json
{"messages":[{"seq":25,"payload":{"kind":"say","from":"player:rowan","from_name":"Rowan","to":"session","text":"evening"}},{"seq":26,"reply_to":"1","payload":{"kind":"queued","intent":"mcp-wait","actor":"aldric","verb":"wait"}}]}
```

The hello comes as a `spook/event` notification whose params are the message:

<!-- example: mcp-event -->
```json
{"jsonrpc":"2.0","method":"spook/event","params":{"payload":{"kind":"hello","version":18,"commands":["status","perceive","queue","say","commit","release","claim"],"token":"<token>","pack":{"menu":[{"id":"leave_door_note","kind":"habit","target":"none"},{"id":"restock_lamp_oil","kind":"habit","target":"none"},{"id":"wait","kind":"verb","target":"none"},{"id":"travel","kind":"verb","target":"path"},{"id":"exert","kind":"verb","target":"none"},{"id":"strike","kind":"verb","target":"actor"},{"id":"take","kind":"verb","target":"item"},{"id":"drop","kind":"verb","target":"item"},{"id":"wield","kind":"verb","target":"item"},{"id":"unwield","kind":"verb","target":"none"}],"control_types":{"aldric":"npc","bram":"npc","briar":"npc","harbormouse":"pc","mira":"npc","rowan":"pc","wren":"pc"},"places":{"docks_shop":"The shop faces the water. Tins sit in a row. Oil is on the shelf.\n","docks_street":"The street runs between the shop and the rooms. The street is quiet.\n","gate_yard":"Wagon ruts cross the mud behind the street. A stick leans by the post. Briar stands in the ruts, and a mill cart sits across the lane.\n","loft":"A ladder leads to a dry loft above the yard.\n","mill_lane":"The lane runs past a small mill. Flour dusts the step.\n","mira_rooms":"A lamp burns in the room, past the shop's back stair.\n","wheel_shed":"The shed smells of grease. A nail by the door holds a wooden chock.\n"},"cast":{"aldric":"Aldric sweeps the shop and greets the dock hands.\n","bram":"Bram walks the night watch between the street and the shop.\n","briar":"Briar blocks the yard and does not step aside.\n","harbormouse":"Harbormouse walks the night street, sleeps in a coil of rope, and carries a bitter tonic.\n","mira":"Mira keeps the shop neat and the shelves stocked.\n","rowan":"Rowan keeps the shop and walks the street.\n","wren":"Wren mends nets on the street and keeps the tide chart in their head.\n"}}}}}
```

An `initialize` opens a session and is never refused, even when the GM role is claimed. POST it with `Accept` listing both `application/json` and `text/event-stream` and with `Content-Type: application/json`. Keep the `mcp-session-id` response header, and send the negotiated `protocolVersion` as `MCP-Protocol-Version` on every later request.

The session's `GET /mcp` event stream opens the session's GM connection, which takes the free GM claim, and its first event is the hello. Call a command only after the hello: a session with no event stream holds no claim, so its tool calls are `NOT_IN_SPEC`. Hold that one stream open. When it closes or a DELETE names the session, the session ends and the GM claim is held for the reconnect window, and `release` releases it at once. Keep the hello's `token`: to come back, open a new session and its event stream, whose hello has no token, and call the `claim` tool with `token` and `last_seq`, the last `seq` the old session read. Its result lists the messages the old session had not read and the `say` and `round` messages kept while it was away, then `status`, and any other session's event stream closes and that session ends. A GET while another session's stream holds the GM claim, or a second GET for a session that already has its stream, is refused on that stream as its only event, and nothing else closes:

<!-- example: mcp-gm-taken -->
```json
{"jsonrpc":"2.0","method":"spook/event","params":{"seq":28,"payload":{"kind":"refused","code":"GM_TAKEN"}}}
```

## Coding agent clients

```sh
cp -r tests/packs/docks /tmp/docks
spook run /tmp/docks
```

Register `http://127.0.0.1:9738/mcp`. The key names below are the ones each client documents for streamable HTTP.

Claude Code:

```sh
claude mcp add --transport http spook http://127.0.0.1:9738/mcp
```

Or in `.mcp.json`:

```
{
  "mcpServers": {
    "spook": {
      "type": "http",
      "url": "http://127.0.0.1:9738/mcp"
    }
  }
}
```

Grok Build, in `~/.grok/config.toml`. The key is `url` under `[mcp_servers]`, not a `mcpServers` JSON file.

```toml
[mcp_servers.spook]
url = "http://127.0.0.1:9738/mcp"
```

Cursor, in `.cursor/mcp.json`:

```
{
  "mcpServers": {
    "spook": {
      "url": "http://127.0.0.1:9738/mcp"
    }
  }
}
```

Gemini CLI, in `~/.gemini/settings.json`. `httpUrl` is the streamable HTTP key. `url` is SSE.

```
{
  "mcpServers": {
    "spook": {
      "httpUrl": "http://127.0.0.1:9738/mcp"
    }
  }
}
```

Windsurf, in `~/.codeium/windsurf/mcp_config.json`. The key is `serverUrl`.

```
{
  "mcpServers": {
    "spook": {
      "serverUrl": "http://127.0.0.1:9738/mcp"
    }
  }
}
```

Claude Desktop's config file only takes stdio. `mcp-remote` reaches the MCP endpoint:

```
{
  "mcpServers": {
    "spook": {
      "command": "npx",
      "args": ["mcp-remote", "http://127.0.0.1:9738/mcp"]
    }
  }
}
```

The event stream carries the hello or a refused claim, and nothing else. `release` answers after the GM claim is released.

## Limits

- A client message is at most 8 KiB. A longer one is `LINE_TOO_LONG` and the connection stays up. One over 64 KiB closes the connection with no reply. An MCP request body is at most 1 MiB, and a longer one is HTTP 413.
- A connection that sends nothing for 10 seconds after the hello is closed.
- A player connection may send 5 messages a second, bursting to 10. A message past that waits on its own connection, and other connections are not slowed.
- Each connection queues at most 512 messages and 64 KiB for sending. A client that stops reading is dropped like any closed connection, and other connections keep their messages.
- An `/mcp` GM that makes no call keeps at most 256 messages and 64 KiB for its next result, the oldest dropped, and keeps the GM claim.
- The reconnect window is five minutes. A claim whose connection stays gone past it is released, and the GM hears a `presence` without it.
- The GM claim has the same reconnect window. Released after it, the GM claim is free for the next GM, and the host console says `gm claim released`.

## Errors

A refusal is a `refused` payload, and the connection stays up. `detail` is there only when the refusal names a thing: the locked text or the unaffordable id of a verb.

| Code | What the client should do |
|---|---|
| `SESSION_FULL` | Stop. Three PCs are claimed. Try again only after a claim is released. |
| `GM_TAKEN` | Stop. Another GM connection holds the GM role. Try again only after it is released, or after the reconnect window runs out once it drops. |
| `PC_TAKEN` | That PC is held. Claim another. |
| `CHOOSE_PC` | Claim one of the PCs in the hello's `open`. An empty `open` means none is free. |
| `SCHEMA` | Fix the message: its shape, its command, or its arguments. |
| `NOT_IN_SPEC` | The verb has no rule that applies, its target or the actor in a say's `to` is not in sight, `commit` set `include_round` false with a verb queued, or the claim was released or, over MCP, never held. |
| `LINE_TOO_LONG` | Send a message under 8 KiB. |
| `UNSCOPED_PERCEIVE` | Send `perceive` with `scope` set to `"world"`, `{"place": "<id>"}` or `{"actor": "<id>"}`, with a bare actor id. |
| `ACTOR_MISMATCH` | That actor is a player's, or the verb is not this actor's. |
| `NO_EXIT`, `CANT_AFFORD`, `MISSING_ITEM`, `NOT_A_WEAPON`, `BUSY` | The verb was not queued. `BUSY` clears when the character is free. |
| `AMBIGUOUS_NAME` | Two things in sight, or two PCs, share that name. Name one by an id `detail` lists. |
| `UNKNOWN_VERB`, `UNKNOWN_ID` | That verb or id is not in the world, or the token is no claim's. |
| `INELIGIBLE`, `OUT_OF_RANGE`, `BUDGET`, `VIEWER_MISMATCH`, `SESSION_EMPTY` | The rules refused the change, and nothing of it was kept. `INELIGIBLE` is also a verb whose rule's `if` does not hold. |
| `COMMIT_CONFLICT` | Another process holds the pack. Stop. |
| `HAND_EDIT` | The save was edited by hand. Stop until it is migrated. |
| `JOURNAL_DIVERGED` | The journal no longer replays. `spook verify` names the record. Stop. |
| `STORE_IO` | The disk refused a read or a write. Stop until the operator fixes it. |
| `PACK_REV_MISMATCH` | The save does not match the pack. Stop. |
| `RULES_REV_MISMATCH` | The save was written by other rules. Start a fresh save. This fails at pack open, before any claim. |
| `TRIGGER_LEAK` | Never sent. `spook check` raises it for a pack whose change rule can show a viewer a change they cannot see. |

The MCP endpoint answers with an HTTP status before any claim: 400 for an `MCP-Protocol-Version` it does not know, 403 for a wrong `Host` or `Origin`, 405 for a DELETE that names a version with no session, 406 for an `Accept` without both types, and 413 for a body over 1 MiB.

## Compatibility

- A client ignores a payload `kind` and a field it does not know.
- Spookery is pre-release, so the protocol keeps one shape. A breaking change bumps `version`, replaces the recorded session and keeps no alias for the old shape.
- The hello announces `version` and the commands.
- Version 2 broke version 1 once, on purpose: clocks left the wire with world clocks. `clocks` left `actor_view` and `resume`, `pause` left `status`, `PAUSED_CLOCK` left the refusal codes, and `view.status` became `view.cant_act`. `view.world_meters` was added. The session recorded against version 1 was replaced by one recorded against version 2.
- Version 2 dropped one field before any release, on purpose: `CHOOSE_PC` no longer lists the open PCs in `detail`, since the hello's `open` already does, so `detail` is always a string. The version stayed 2 because no build had shipped.
- Version 2 renamed two things before any release, on purpose, when game time became ticks: an exit's `minutes` became `ticks`, and the changed key `live_acts_this_hour` became `live_acts_this_window`. The recording took the docks pack's new `pack_rev` with them. The version stayed 2 because no build had shipped.
- Version 2 renamed one more thing before any release, on purpose, when the engine stopped counting days: the changed key `idle_acts_today` became `idle_acts_this_window`, and `cant_act` names where a journey ends as `until tick N`, not a clock time. The recording took the docks pack's new `pack_rev` with it. The version stayed 2 because no build had shipped.
- Version 2 narrowed one field before any release, on purpose, when every move got one start and finish: `cant_act` now means the viewer can't send a move at all, and being busy moved to the new `busy`. A walk's line moved with it. The version stayed 2 because no build had shipped.
- Version 2 narrowed `status` before any release, on purpose: `pack` is now required, so a GM client no longer allows for a host that leaves it out. The version stayed 2 because no build had shipped.
- Version 2 renamed the command fields before any release, on purpose, so a client body is named by `kind` like a server body: a client body's `word` became `kind`, and the `words` of `hello` and `help` became `commands`. The command names did not change. The recording took the new names with it. The version stayed 2 because no build had shipped.
- Version 2 respelled eight changed keys before any release, on purpose, so every key is `<collection>_<component> <id> <entry>`: `modifier` became `actor_modifier`, `exit_open` became `place_exit_open`, `actor_known_fact` became `actor_known_facts`, `actor_wielded` became `actor_wielded_item`, `note` became `world_note`, and `last_act_round`, `idle_acts_this_window` and `live_acts_this_window` took the `actor_` prefix. The recording took the new keys with it. The version stayed 2 because no build had shipped.
- Version 2 renamed the cast's role before any release, on purpose, so the cast and the engine say the same word: `pack.kinds` in `status` became `pack.control_types`, and a cast file's `kind` became `control_type`. The values did not change. The recording took the new name and the docks pack's new `pack_rev` with it. The version stayed 2 because no build had shipped.
- Version 2 split one body before any release, on purpose, so a client writes the change sentences as it writes the view: `lines` now carries only narrate lines, and the changes a round showed a player moved to the new `changes`, as data: each change names its component as open text and carries its values as JSON values, so a new component needs no protocol change. The recording took the new body with it. The version stayed 2 because no build had shipped.
- Version 2 renamed a say's listener before any release, on purpose, so a say reads `from`, `to` and `as`: `address` and its `place` or `actor` key became one `to`, which is `"table"`, `{"place": "<id>"}` or `{"actor": "<id>"}`, in the `say` command, the `say` message and the session tape. The schema's `$defs/Say` became `$defs/Speech`, and a speech's `recipients` became `recipient_ids` on the `say` message and the tape. The recording took the new key with it. The version stayed 2 because no build had shipped.
- Version 2 renamed every identifier to `id` before any release, on purpose, so `name` is only text a player reads: a `help` command's `name` and a `status` menu row's `name` became `id`, and an exit's `name` and `to` became `exit_id` and `place_id`, with `name` now the text a player reads for it. A `say` gained `from_name`, and `entry_name` is left out for an entry with no name, such as a meter. The recording took the new names and the docks pack's new `pack_rev` with it. The version stayed 2 because no build had shipped.
- Version 2 renamed a note's readers and place before any release, on purpose, so every identifier is `id` or ends in `_id`: a note's `to` and `place` became `to_ids` and `place_id` on `NoteView`, and the same names in pack note effects and journal note effects. The recording took the new names and the docks pack's new `pack_rev` with it. The version stayed 2 because no build had shipped.
- Version 2 narrowed a roll before any release, on purpose, when a rule's `check:` replaced `roll:`: a `committed` roll dropped `faces` and `stat`, and `target` became `success_at`. The check's dice are a line in `dice`, like any other number's. The recording took the docks pack's new `pack_rev` with it. The version stayed 2 because no build had shipped.
- Version 2 added fields a player window needs, and the version stayed 2 because each only adds: `view.items_carried` and `view.wielded_item_id`, a meter's `name` in `actor_view` and its `entry_name` in `changes`, a `map` place's `place_id`, and `round_index` and `world_time` in `claimed`. The recording took the docks pack's new `pack_rev` with it.
- Version 2 renamed two `claimed` fields on purpose, so each says what it holds: `missed` became `missed_messages` and `gap` became `is_missed_truncated`. The alpha pre-releases send and read the old names. A client and a host from either side of the rename still play, but a reconnect shows no missed messages, since each side ignores a field it does not know. The recording has neither field.
- Version 2 renamed the GM `queue` field and the actor id on `status.queued[]` before any release, on purpose, so they match the other actor ids: `actor_id` became `actor`. There is no alias for the old key. The recording took the new name with it. The version stayed 2 because no build had shipped.
- Version 3 broke version 2 once, on purpose, when known facts left the engine: a place's public facts moved into its prose, and what someone has found out became a flag, which never reaches a player. `known_facts` and `unknown_mentions` left `actor_view`, `fact_ids` left a note, `max_body_chars` left the GM's `perceive`, the changed key `actor_known_facts` went, and `ILLEGAL_KNOWLEDGE` left the refusal codes. The session recorded against version 2 was replaced by one recorded against version 3.
- Version 4 broke version 3 once, on purpose, when a path became an entity: a door's open state is the path's `open` flag, one for both ends of a two-way path. The changed key `place_exit_open <place> <exit>` became `path_flag <path> open`, a walker's place in `actor_view` and in a `place` change became `path:<path>` instead of `exit:<place>.<exit>`, and an exit in `actor_view` and `map` gained `path_id`, the path it walks, and lost `exit_id`. A verb that takes an exit reports `"target":"path"` in `help` and `status`, and a journal intent names its exit under the target key `path`, not `exit`. The session recorded against version 3 was replaced by one recorded against version 4.
- Version 5 broke version 4 once, on purpose, so a view's place has the shape of a `map` place: the flat `place`, `place_name` and `exits` of `actor_view` became one `place` with `place_id`, `name` and `exits`. It also added `view.nearby`, the places past those exits that the viewer's `map` knows, so a window draws them from the view without sending `map`. The session recorded against version 4 was replaced by one recorded against version 5.
- Version 6 broke version 5 once, on purpose, so a key drops an `_id` suffix it reads clearly without and a player's verb is called `verb`: an exit's `path_id` and `place_id` became `path` and `place`, an `actor_view` or `map` place's `place_id` became `place`, a note's `to_ids` and `place_id` became `to` and `place`, `view.wielded_item_id` became `wielded_item`, a change's `component_id`, `entity_id` and `entry_id` became `component`, `entity` and `entry`, a speech's `recipient_ids` became `recipients`, `commit`'s `session_id` became `session`, and `move` in `queue`, `queued` and `status.queued[]` became `verb`, with `UNKNOWN_MOVE` now `UNKNOWN_VERB`. There is no alias for an old key. The session recorded against version 5 was replaced by one recorded against version 6.
- Version 7 broke version 6 once, on purpose, so the client schema names a pack verb's arguments with the glossary's word: `$defs/MoveArgs` in the client schema became `$defs/VerbArgs`. Its fields did not change. There is no alias for the old name. The session recorded against version 6 was replaced by one recorded against version 7.
- Version 8 broke version 7 once, on purpose, so the wire drops a field and a code that nothing produced: `view.cant_act`, which nothing set, and `ENGINE_ON_PLAYER`, which nothing raised. A busy viewer is still shown by `view.busy`. `TRIGGER_LEAK` stays in the codes because `spook check` and the journal share them with the wire. There is no alias for either. The session recorded against version 7 was replaced by one recorded against version 8, which differs only in the hello's `version`.
- Version 9 broke version 8 once, on purpose, so check only means comparing fixed data against a rule: a rule's `check:` became `attempt:`, and the player's `check` message became `attempt_outcome`. The attempt's result is still a `Roll` in `committed.rolls`. Its fields did not change. There is no alias for the old kind or key. The session recorded against version 8 was replaced by one recorded against version 9, which also takes the docks pack's new `pack_rev`.
- Version 10 broke version 9 once, on purpose, so the wire calls the live game a session: the audience `"table"` became `"session"` in the `say` command, the `say` message and the session tape, `TABLE_FULL` became `SESSION_FULL`, and `TABLE_EMPTY` became `SESSION_EMPTY`. Refusal sentences that said the table now say the session. There is no alias for an old value or code. The session recorded against version 9 was replaced by one recorded against version 10.
- Version 11 broke version 10 once, on purpose, so the wire drops a code that nothing raises: `UNKNOWN_EFFECT`, which only a journal effect the engine does not run could raise, and the journal stores no effects. There is no alias for it. The session recorded against version 10 was replaced by one recorded against version 11, which differs only in the hello's `version`.
- Version 12 broke version 11 once, on purpose, so the wire says claim, role, scope and position, not seat, owner or place: `SEAT_TAKEN` became `PC_TAKEN`, the `SESSION_EMPTY` sentence "Nobody is seated." became "No player is in the session.", a `help` command's `owner` became `scope`, a `status` cast entry's `control_type` `pc_template` became `pc`, and an `actor_view`'s `place` became `position`. It also names a change version 11 made without a bump: the changed key `actor_place <id>` became `actor_position <id>`. There is no alias for an old value, key or code. The session recorded against version 11 was replaced by one recorded against version 12, whose lines name their `connection`, not their `seat`.
- Version 13 broke version 12 once, on purpose, so the wire names what a rule's `show` sends as text: the body `lines` became `text`. Its `text` field did not change. There is no alias for the old kind. The session recorded against version 12 was replaced by one recorded against version 13.
- Version 14 broke version 13 once, on purpose, so the wire says payload and description, as the glossary does: every message's `body` became `payload`, an `actor_view`'s `body` became `description`, the published `server.json` became `host.json`, and a GM refused because another GM holds the GM role gets the new `GM_TAKEN`, not `SESSION_FULL`. There is no alias for an old key or code. The session recorded against version 13 was replaced by one recorded against version 14.
- Version 15 broke version 14 once, on purpose, so the `actor_view` is the one message that carries a note's text: the `resume` a player got before each `actor_view` left the wire, since every note in it was already in that `actor_view`. There is no alias for the old kind. The session recorded against version 14 was replaced by one recorded against version 15.
- Version 15 added `show_effects` and `refused` to `committed`, and the version stayed 15 because each only adds.
- Version 15 added `waiting_on` to `status`, and the version stayed 15 because it only adds.
- Version 15 added `actors` to `status`, and the version stayed 15 because it only adds.
- Version 15 kept its number when `/mcp` moved the messages from between calls into tool results and `ToolResult` gained `is_missed_truncated`, because no message changed shape.
- Version 16 broke version 15 once, on purpose, so the GM can read one place or the whole world and not only what one actor sees: the `as` of `perceive` became `scope`, which is `"world"`, `{"place": "<id>"}` or `{"actor": "<id>"}`. It also added the replies `place_view` and `world_view`, and renamed the `view` reply `actor_view`. There is no alias for the old key. The session recorded against version 15 was replaced by one recorded against version 16.
- Version 17 broke version 16 once, on purpose, so the pack's text for the GM and each place's staging have separate names: `pack.gm_notes` in `status` became `pack.gm_brief`, and each place's GM-only staging is `gm_notes` in the `place_view` of `perceive`. There is no alias for the old key. The session recorded against version 16 was replaced by one recorded against version 17.
- Version 18 broke version 17 once, on purpose, so the pack goes to each GM connection once and not in every `status`: `pack` left `status`, and a GM connection's hello now holds it, on `/gm` and on the `/mcp` event stream. The session recorded against version 17 was replaced by one recorded against version 18.
- The recorded session must still replay. Each message it got must still arrive at that connection, in order, with every field it had and the same value. New kinds and fields may come between. Only `seq`, which a new kind moves, and `token`, which each host mints, may differ.
- The journal and refusal codes stay strict: `spook verify` fails on a code it does not know.
