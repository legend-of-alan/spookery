# Protocol

This page is the wire a player client or a GM speaks to `spook run`. [Engine guarantees](engine-guarantees.md) says what the engine promises. Three things make up the wire:

- this page, whose examples are one live session of `tests/packs/docks`. No test checks them, so whoever edits the wire or the docks pack updates them by hand.
- the JSON Schema, [`client.json`](../crates/protocol/schema/client.json) for what a client sends and [`host.json`](../crates/protocol/schema/host.json) for what the host sends. A test fails when the schema `spookery-protocol` derives with its `schema` feature is not the published one.
- the recorded session, [`recorded.jsonl`](../crates/protocol/sessions/recorded.jsonl), a player and a GM recorded against version 22. The `compatibility-replay` CI job replays it against each build.

In the examples, Rowan is the player, in the shop, at game time 1080. A tick is game time. A round is one batch of intents.

## Connect

The game port is a WebSocket endpoint. A player opens `ws://127.0.0.1:<game>/player` and a GM opens `ws://127.0.0.1:<game>/gm`. The default game port is `127.0.0.1:9737`. `spook ai-gm`, the model GM, connects to `/gm`, and so does any GM you write.

`--addr 127.0.0.1:0` asks the operating system for the port. The bind is loopback, and any other address is refused before the pack opens. Once the port is bound, and before the host serves, `spook run` prints one line on stdout with the address:

<!-- example: listening -->
```json
{"kind":"listening","game":"127.0.0.1:58439"}
```

`/player` and `/gm` take `Host: 127.0.0.1` only, so `localhost` is 403. An `Origin`, when sent, is `http://127.0.0.1` on any port. Anything else is 403. There is no account and no connection secret.

## Assets

Every pack has [assets](pack-reference.md#assets) for a graphics client. The host makes them one file when it starts, and the `asset_bundle` of each `login` names it:

- `hash` is the BLAKE2s-256 of the file, as 64 lowercase hex digits. The same assets have the same hash on every host, so a client that caches the file under its hash downloads it once.
- `url` is the path to `GET` on the game port, `/assets/<hash>`.
- `bytes` is the file's length, at most 256 MiB. `spook run` refuses to start on more.

The answer is the file and nothing else. A hash the host does not serve is 404, and the `Host` and `Origin` rules above hold here too. Check the file against `hash` before you use it. The answer has no CORS header, so a page in a browser cannot read it.

The file is an 8-byte big-endian length, an index of that many bytes, and then the bytes of each asset one after another. The index is one JSON object:

- `meshes` maps an area id to its mesh's file.
- `actors` and `equipment` are those of the pack's `assets/manifest.yaml`. A client draws equipment over its actor in the order `legs`, `body`, `head`, `weapon`, and never draws an `accessory`.
- `grids` maps an area id to its `grid` as the area file writes it: its `size` and the `tiles` that differ from flat, open ground, later ones over earlier ones. An `actor_view` gives positions on this grid and never the grid itself.
- `max_climb` is how much higher than its own tile an actor may step.
- `files` lists each asset's `file` and its length as `bytes`, in the order their bytes follow. A `file` is a path from the pack root.

## The envelope

Every message, the client's and the host's alike, is one JSON object in one WebSocket text message: `id`, `seq`, `reply_to` and a nested `payload`. A binary message is `SCHEMA`.

- `id` is the client's choice. The host copies it into `reply_to` on the one reply to that message.
- `seq` is set by the host on everything it sends but the login, from one counter for the host. A message several connections get has the same `seq` on each. A connection's `seq`s only grow, but they skip the messages other connections got.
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

## Login

The host speaks first, with `version`, the `commands` this connection may send, and, on `/player`, `open`, the PCs nobody holds now, `taken`, the PCs held now, and `pc_names`, each of those PCs' name by id. On `/gm` it also carries `pack`, the menu, each cast entry's `control_type` (`npc` or `pc`), the area and cast prose, and `gm_brief`, the pack's tone, narrative style and story goal for the GM from `pack.yaml`, as written. A claim on an open PC is still refused with `SESSION_FULL` while three PCs are claimed. On a GM connection that takes the GM claim, `token` takes that claim back from a new connection, so treat it as a secret. Each is left out when empty. On both, `asset_bundle` says where to get the pack's [assets](#assets). A player's commands are the host's own and then every verb the pack's rules name.

<!-- example: player-login -->
```json
{"payload":{"kind":"login","version":22,"commands":["claim","release","say","look","help","map","cancel","ask","chock","drop","equip","exert","strike","take","travel","unequip","use","wait"],"open":["harbormouse","rowan","wren"],"pc_names":{"harbormouse":"Harbormouse","rowan":"Rowan","wren":"Wren"},"asset_bundle":{"hash":"98d581b08b4cd75cdc84ddd573570b8edd31e06be5030838ad5c4d30c1fac981","url":"/assets/98d581b08b4cd75cdc84ddd573570b8edd31e06be5030838ad5c4d30c1fac981","bytes":4543}}}
```

<!-- example: gm-login -->
```json
{"payload":{"kind":"login","version":22,"commands":["status","perceive","queue","say","release","claim"],"token":"<token>","pack":{"menu":[{"id":"leave_door_note","kind":"habit","target":"none"},{"id":"restock_lamp_oil","kind":"habit","target":"none"},{"id":"wait","kind":"verb","target":"none"},{"id":"move","kind":"verb","target":"tile"},{"id":"travel","kind":"verb","target":"exit"},{"id":"exert","kind":"verb","target":"none"},{"id":"strike","kind":"verb","target":"actor"},{"id":"take","kind":"verb","target":"item"},{"id":"drop","kind":"verb","target":"item"},{"id":"equip","kind":"verb","target":"item"},{"id":"unequip","kind":"verb","target":"item"}],"control_types":{"aldric":"npc","bram":"npc","briar":"npc","harbormouse":"pc","mira":"npc","rowan":"pc","wren":"pc"},"areas":{"docks_shop":"The shop faces the water. Tins sit in a row. Oil is on the shelf.\n","docks_street":"The street runs between the shop and the rooms. The street is quiet.\n","gate_yard":"Wagon ruts cross the mud behind the street. A stick leans by the post. Briar stands in the ruts, and a mill cart sits across the lane.\n","loft":"A ladder leads to a dry loft above the yard.\n","mill_lane":"The lane runs past a small mill. Flour dusts the step.\n","mira_rooms":"A lamp burns in the room, past the shop's back stair.\n","wheel_shed":"The shed smells of grease. A nail by the door holds a wooden chock.\n"},"cast":{"aldric":"Aldric sweeps the shop and greets the dock hands.\n","bram":"Bram walks the night watch between the street and the shop.\n","briar":"Briar blocks the yard and does not step aside.\n","harbormouse":"Harbormouse walks the night street, sleeps in a coil of rope, and carries a bitter tonic.\n","mira":"Mira keeps the shop neat and the shelves stocked.\n","rowan":"Rowan keeps the shop and walks the street.\n","wren":"Wren mends nets on the street and keeps the tide chart in their head.\n"}},"asset_bundle":{"hash":"23502d03d775933126978fcd972092e8287bf76d0e7b320eaf35832666c7e1a8","url":"/assets/23502d03d775933126978fcd972092e8287bf76d0e7b320eaf35832666c7e1a8","bytes":4942}}}
```

One GM holds the GM claim at a time. A second GM while a GM connection holds the claim gets one `refused` with `GM_TAKEN`, and the connection closes.

A GM connection that closes or is dropped leaves the GM claim held, like a player's claim, for the same reconnect window of five minutes. While it is away, no other GM can take the role, and rounds go on while a player holds a PC. A GM that connects meanwhile opens with a login that has no `token`. It holds no claim, so its commands are `NOT_IN_SPEC`, and its `claim` with another token is `UNKNOWN_ID`. The returning GM opens a new connection and sends `claim` with `token` and `last_seq`, the last `seq` it read:

<!-- example: gm-claim-token -->
```json
{"id":"c1","payload":{"kind":"claim","args":{"token":"<token>","last_seq":32}}}
```

The GM claim moves to the new connection, and the host closes every other GM connection. The claim keeps each `say` and `round` sent to the GM, whether or not the GM is connected, except the reply to the GM's own `say`. The GM gets the newest kept messages after `last_seq`, oldest first, at most 256 and as many as fit in 48 KiB with the `status`. Then comes `status` as the reply, whose `is_missed_truncated` is `true` when a message after `last_seq` was dropped. `claim` with `actor`, or from the connection that holds the GM claim, is `SCHEMA`. A token the GM claim does not hold is `UNKNOWN_ID`, and so is the token of a GM claim that was released or whose window ran out. When the window runs out, the host also closes the GM connections that opened while the GM was away. The next GM to connect after that takes the claim under a new token.

## Commands

Each command reads `args` as one type, and the schema's `$defs` in `client.json` hold each type under the name below. A command a connection's login did not list is `SCHEMA`, and so are arguments of the wrong shape or with a key the type does not name. Nothing is written for a refused command.

| Command | Role | `args` | Reply |
|---|---|---|---|
| `claim` | player | `ClaimArgs`: `actor`, or `token` and `last_seq` | `claimed`, then an `actor_view` |
| `claim` | GM | `TokenClaimArgs`: `token` and `last_seq` | the newest messages kept after `last_seq` that fit, then `status`, with `is_missed_truncated` when older ones were dropped |
| `release` | both | `NoArgs` | `released` |
| `say` | both | `SayArgs`: `to` and `text`, and for the GM `as` | the sender's own `say` |
| `look` | player | `NoArgs` | `actor_view` |
| `help` | player | `NoArgs` | `help` |
| `map` | player | `NoArgs` | `map` |
| `cancel` | player | `NoArgs` | `queued` |
| a pack verb | player | `VerbArgs`: `target`, when the verb takes one | `queued` |
| `status` | GM | `NoArgs` | `status` |
| `perceive` | GM | `PerceiveArgs`: `scope` | `actor_view`, `area_view` or `world_view` |
| `queue` | GM | `QueueArgs`: `actor`, `verb`, `id`, `target`, `to`, `hold_ticks`, `round_index`, `rationale_code` | `queued` |

### claim and release

A player claims one PC, and the host holds three claims at most. A command other than `claim` before a claim is `CHOOSE_PC`. The login already listed the open PCs:

<!-- example: player-choose-pc -->
```json
{"seq":4,"reply_to":"c1","payload":{"kind":"refused","code":"CHOOSE_PC"}}
```

`actor` names the PC by id or by name, ignoring case and outer spaces. A PC another claim holds is `PC_TAKEN`, a fourth claim is `SESSION_FULL`, a name two PCs share is `AMBIGUOUS_NAME`, and anything that names no live PC is `SCHEMA`. A refused claim leaves the connection up.

A connection that closes or is dropped leaves its PC held and present, so no other player can claim it, the GM cannot queue for it, and rounds still count it. The claim lasts until a `release`, until its connection stays gone past the reconnect window of five minutes, or until `spook run` stops. The host runs no round when it releases a claim. Presence is kept in memory and does not bump `state_rev`. The GM hears a `presence` whenever a claim starts or ends:

<!-- example: gm-presence -->
```json
{"seq":3,"payload":{"kind":"presence","actors_present":["rowan"]}}
```

`round_index` and `world_time` in `claimed` are the world's round and tick when it answers, so a client can show them before the next `round`. `token` in `claimed` takes the PC back from a new connection, so treat it as a secret. A held claim keeps the newest 256 messages sent to it. `claim` with `token` and `last_seq`, the last `seq` the old connection read, answers with `missed_messages`, the newest kept messages after `last_seq` that fit in 48 KiB with the view after them, oldest first. A claim keeps no `actor_view` and no reply to a command its player sent, so the speech, texts and changes the player missed come back, then one current `actor_view`. A missing `last_seq` means 0. `is_missed_truncated` is `true` when a message after `last_seq` was dropped. The `actor_view` after it is current either way. A connection that held the claim before lets go of it and stays up. A released claim's token is `UNKNOWN_ID`, and so is the token of a claim the host released when its reconnect window ran out.

<!-- example: player-claim-token -->
```json
{"id":"c1","payload":{"kind":"claim","args":{"token":"<token>","last_seq":23}}}
```

<!-- example: player-claimed-token -->
```json
{"seq":23,"reply_to":"c1","payload":{"kind":"claimed","actor":"rowan","token":"<token>","round_index":2,"world_time":1082,"missed_messages":[{"seq":22,"payload":{"kind":"say","from":"gm","to":"session","text":"still there?"}}]}}
```

A new claim's `claimed` carries `scrollback` instead, the newest lines of speech this PC heard before, at most 20 and as many as fit in 48 KiB with the view after them, oldest first.

A GM's `release` releases the GM claim before its reply, and its token takes nothing back. A later command on that connection is `NOT_IN_SPEC`. A dropped GM connection holds the GM claim for the reconnect window, as the login section says.

### say

`to` names who hears it: `"session"`, `{"area": "<id>"}` or `{"actor": "<id>"}`. A player's say to an actor is read as one line, the actor then `text`, so `spook play` sends `say Mira Vell hi` (or `tell Mira Vell hi`, the same line) as `to` `{"actor": "Mira"}` and `text` `Vell hi`. The longest run of leading words that names an actor in sight, by id or name and ignoring case and outer spaces as a verb's target does, is who it is said to, and the rest is the text. A name two in sight share is `AMBIGUOUS_NAME`, with the same `detail` as a verb's target. A line that names nobody in sight is said to `"session"`, its text the whole line. `text` is at most 4096 characters. The host sets `from` from the connection: `player:<id>` or `gm`. A `from` in `args` is `SCHEMA`. The GM may add `as`, the bare id of an NPC, to speak as that NPC, and `from` is then `npc:<id>`. A `say` message carries `from_name`, the speaking PC's or NPC's name, and leaves it out when the GM speaks as itself. An `as` that names a PC, no actor or anything but a bare id is `SCHEMA`, and so is a player's `as`. A GM say with `as` and no `to` is heard where that NPC stands. Any other say without `to` is `SCHEMA`. An `area` say from a player or from the NPC in `as` must name where that speaker stands, or it is `SCHEMA`. A say puts one line of speech on the session tape and takes no round. Every claim that hears it gets one `say` under one `seq`, and the sender's copy is the reply. The GM's copy lists `recipients`, the claimed PCs who heard it, so an NPC is never in it.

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

A pack verb is a command of its own, its target in `target`. The target is an id or a name the player sees, ignoring case and outer spaces. An exit answers to its own id and name, and to the area it goes to, by id or name. A tile is `x,y`, such as `{"kind":"move","args":{"target":"2,3"}}`: two decimal numbers with no spaces. A name that two things in sight share is refused `AMBIGUOUS_NAME` before it is queued, and `detail` is that name and every id that has it, `Briar: bram, briar`. The reply is `queued`, and the GM gets the same `queued` under the same `seq`. `intent` is the queue id. The verb runs on the next heartbeat ([Rounds](#rounds)).

<!-- example: player-exert -->
```json
{"id":"c3","payload":{"kind":"exert"}}
```

<!-- example: player-queued -->
```json
{"seq":9,"reply_to":"c3","payload":{"kind":"queued","intent":"150ad41608eafe8bfb76d88485e665c77021363782bbb8bc1f5eafb2345ac8b6","actor":"rowan","verb":"exert"}}
```

`cancel` is a verb too, and a busy player may send it. It drops the PC's own action under way when its rule says `cancellable`, with no refund, and the action never ends. With nothing to cancel, or an action whose rule does not allow it, `cancel` is refused `INELIGIBLE` and the action still lands.

A verb the host can judge at once is refused before it is queued. Here Rowan sent `travel` with `target` `stairs`, and `detail` is the pack's locked text:

<!-- example: player-no-exit -->
```json
{"seq":21,"reply_to":"c5","payload":{"kind":"refused","code":"NO_EXIT","detail":"The stair door is locked."}}
```

`look` takes no round and answers with a fresh `actor_view`. `help` and `map` take none either, and answer with data the client prints. `help` lists the player commands but `claim`, then each pack verb this PC can use here and now. Each command has its `id`, as the player types it, and a `target`: `none`, `actor`, `area`, `exit`, `tile` or `item`. `names` lists what the PC can name for it now, by the names the player reads: the exits from here, the actors or items it may name, or the areas it visited. A `tile` verb has no `names`, since a player may name any tile. A cast member's or item's verb carries that `scope` id, and its name as its one name, so it reads as `ask Briar`, and it shows only while they are in sight. A verb whose `if` fails now is left out, but cost is not checked. The exits and the busy line are in the `actor_view`, not in `help`.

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
  {"id":"equip","target":"item","names":["Lamp oil"]},
  {"id":"exert","target":"none"},
  {"id":"move","target":"tile"},
  {"id":"strike","target":"actor","names":["Aldric"]},
  {"id":"take","target":"item","names":["Lamp oil"]},
  {"id":"travel","target":"exit","names":["Docks Street","stairs"]},
  {"id":"unequip","target":"item","names":["Lamp oil"]},
  {"id":"wait","target":"none"}
]}}
```

`map` lists each area the PC's save says they visited, by `area` and `name`, with the exits they saw there when they last stood there at the end of a round. A hidden exit revealed since then shows only after they go back. Where each exit goes and whether it is `locked` are read now.

<!-- example: player-map -->
```json
{"seq":30,"reply_to":"c4","payload":{"kind":"map","areas":[{"area":"docks_shop","name":"Docks Shop","exits":[{"id":"docks_shop.docks_street","name":"Docks Street","tile":[2,0],"area":"docks_street","area_name":"Docks Street","locked":false},{"id":"stairs","name":"stairs","tile":[2,0],"area":"mira_rooms","area_name":"Mira's Rooms","locked":true}]}]}}
```

### status

The host's state for a GM. `world_time` is the game clock in ticks. `pack_rev` is the pack hash. A client that opened the pack on disk should compare it and leave on a mismatch. `last_round_at` is the save's stamp. `queued` lists the waiting intents. `actors` lists every actor that exists, PCs and NPCs, in id order, each with its `id`, the `area` it is in and, while the GM holds it, `held_until`, the world time the hold ends at. The pack comes in the GM's login, not in `status`.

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
    "pack_rev": "blake2s:72000be2645e0221bd887987242da3e70164d31f1ee7e5275c3e89bfa850a57f",
    "last_round_at": "2026-01-01T00:00:00Z",
    "queued": [],
    "actors": [
      {
        "id": "aldric",
        "area": "docks_shop"
      },
      {
        "id": "bram",
        "area": "docks_street"
      },
      {
        "id": "briar",
        "area": "gate_yard"
      },
      {
        "id": "harbormouse",
        "area": "gate_yard"
      },
      {
        "id": "mira",
        "area": "mira_rooms"
      },
      {
        "id": "rowan",
        "area": "docks_shop"
      },
      {
        "id": "wren",
        "area": "docks_street"
      }
    ]
  }
}
```

### perceive

`scope` names what the GM reads, and the reply follows it:

- `{"actor": "<id>"}` is the `actor_view` that actor would get. The id is a bare actor id, not `player:<id>` or `npc:<id>`.
- `{"area": "<id>"}` is an `area_view`: the area as it is, whatever the actors there can see. It has the area's `name`, its prose as `description`, the `actors` there, the `items` lying there, each with its `tile`, its `meters` when it has any that are not hidden, and its `gm_notes`, the staging only the GM reads, cut at 800 characters, when the area has some. `exits` holds every exit that exists, even one not yet revealed to any actor.
- `"world"` is a `world_view`: `world_meters`, without hidden ones, and `areas`, every area that exists in id order, each with its `id`, `name` and every exit that exists. `actors` in `status` says who is where.

A missing `scope`, the actor `gm`, or an actor id that is not bare is `UNSCOPED_PERCEIVE`. An actor or area id that is not in the world is `UNKNOWN_ID`. `exits` and `actors` have the shape they have in an [`actor_view`](#view). The GM is no actor, so an exit whose `if` asks about the actor who takes it reads as `locked` in an `area_view` and a `world_view`.

<!-- example: gm-perceive -->
```json
{"id":"p1","payload":{"kind":"perceive","args":{"scope":{"area":"docks_shop"}}}}
```

<!-- example: gm-area-scope -->
```json
{"seq":7,"reply_to":"p1","payload":{"kind":"area_view","area":"docks_shop","name":"Docks Shop","description":"The shop faces the water. Tins sit in a row. Oil is on the shelf.","exits":[{"id":"docks_shop.docks_street","name":"Docks Street","tile":[2,0],"area":"docks_street","area_name":"Docks Street","locked":false},{"id":"stairs","name":"stairs","tile":[2,0],"area":"mira_rooms","area_name":"Mira's Rooms","locked":true}],"actors":[{"id":"aldric","name":"Aldric","position":[4,1,0],"rotation":"s"},{"id":"rowan","name":"Rowan","position":[2,0,0],"rotation":"s"}],"items":[{"id":"lamp_oil","count":4,"tile":[2,0],"name":"Lamp oil"}]}}
```

### queue

`actor` is required, and so is `verb` unless the call has `hold_ticks`. `id` becomes the queue id, and the host mints one when it is left out. An `id` already queued, or one a habit of the next round takes, is `SCHEMA`. A PC a player holds takes only that player's verbs, so the GM's verb for it is `ACTOR_MISMATCH`.

<!-- example: gm-queue -->
```json
{"id":"c2","payload":{"kind":"queue","args":{"actor":"aldric","verb":"wait","id":"gm-wait"}}}
```

<!-- example: gm-queued -->
```json
{"seq":8,"reply_to":"c2","payload":{"kind":"queued","intent":"gm-wait","actor":"aldric","verb":"wait"}}
```

`hold_ticks`, a whole number from 0 to 600, holds an NPC, with a verb or alone:

<!-- example: gm-hold -->
```json
{"id":"c3","payload":{"kind":"queue","args":{"actor":"aldric","hold_ticks":100,"id":"gm-hold"}}}
```

<!-- example: gm-hold-queued -->
```json
{"seq":9,"reply_to":"c3","payload":{"kind":"queued","intent":"gm-hold","actor":"aldric","verb":"hold"}}
```

The next round applies its holds in queue order before it picks habits, and applies one even when it refuses the verb sent with it. A held NPC's current action still ends, then it runs no habit and acts only on verbs the GM queues. The hold counts from the world time before that round, so a hold of 1 covers that round, and the NPC runs habits again in the first round that starts at or after `held_until`. A new hold replaces the one before it, and 0 releases the NPC. A hold sent alone takes none of the round's 12 intent slots and none of the NPC's acts. `queued` in the reply and in `status` gives its `verb` as `hold`.

A hold on a PC, claimed or not, is `ACTOR_MISMATCH`. `hold_ticks` that is not a whole number from 0 to 600 is `SCHEMA`, and so is a `target` or a `to` without a `verb`.

### Rounds

While a player holds a PC, the host runs a round every heartbeat, `heartbeat_ms` of real time (600 when the pack leaves it out). It waits for no player and no GM. A round runs what is queued, in queue order. Most rounds are empty ticks: nothing ran and nothing but the clock changed, so nobody gets a message. A verb that is queued with no player there, by the GM or by a player who has left, runs on the next heartbeat too.

Every other round sends each claim one `round` under one `seq`, and the GM's copy carries `report`, what the round did:

<!-- example: player-round -->
```json
{"seq":10,"payload":{"kind":"round","round_index":1,"world_time":1081}}
```

<!-- example: gm-round -->
```json
{"seq":10,"payload":{"kind":"round","round_index":1,"world_time":1081,"report":{"player_verbs":[{"actor":"rowan","verb":"exert"}],"changed_keys":["actor_last_act_round aldric","actor_last_act_round mira","actor_last_act_round rowan","actor_live_acts_this_window aldric","actor_live_acts_this_window mira","actor_live_acts_this_window rowan","world_note note_mira_door"],"rolls":[{"total":8,"success_at":0,"outcome":"success"}],"dice":["2d6 → 5, 2 = 7 + 1"]}}}
```

`round_index` and `world_time` count the empty ticks too, so they can jump between two `round` messages. When a round fails, the host drops the queue. It sends a player one `refused` with no `reply_to` for each verb they had queued, and the GM one.

`player_verbs` lists each player's verb the round ran or refused, by `actor` and `verb`. A verb that takes time is in the round that starts it and in the round that ends it. Each list in `report` is left out when it is empty.

`is_engine_habits_only` is `true` when everything the round gave the GM to narrate came of habits the engine ran and the change rules they fired. Act counts, holds, steps within an area and a text no present player saw don't count. It is left out otherwise.

`changed_keys` are the state keys the round changed, every one of them. Each is spelled `<kind>_<component> <id> <entry>`: the kind is `actor`, `area`, `story` or `world`, the world has no `<id>`, and a component an entity holds one of has no `<entry>`. So a meter is `actor_meter <actor> <id>` or `world_meter <id>`, a modifier is `actor_modifier <actor> <id>`, and an item on a floor is `area_floor_item <area> <item> <x>,<y>`. The keys are:

- `actor_area`, `actor_busy`, `actor_held_until`, `actor_last_act_round`, `actor_idle_acts_this_window` and `actor_live_acts_this_window`, one per actor;
- `actor_flag`, `actor_meter`, `actor_modifier`, `actor_item` and `actor_equipment`, under the flag, meter, modifier, item or equipment slot;
- `area_flag` and `area_meter`, under the flag or meter, and `area_floor_item`, under the item and its tile;
- `story_flag` and `story_meter`;
- `world_flag`, `world_meter`, and `world_note` under the note's id.

A step or a turn within one area has no key. `perceive` gives where an actor stands now.

`changed_keys` lists each key once, in the order the round first changed it. `rolls` holds each attempt's roll: its `total`, the `success_at` it was held to, and its `outcome`. `dice` holds one line for each number that rolled dice, an attempt's `total` among them, in the order rolled. Faces go to the GM only.

`show_effects` holds each text a rule's `show` effect sent to claimed players, with the claimed players who got it as `text` messages under `recipients`. The client decides how to present them. `refused` holds each verb a player or the GM queued that the round refused, with its `actor`, `verb`, `code` and, when the refusal names something, `detail`. A habit the engine picked is not listed:

```json
"show_effects":[{"text":"Briar steps aside.","recipients":["harbormouse"]}],"refused":[{"actor":"harbormouse","verb":"strike","code":"NOT_IN_SPEC"}]
```

## Payloads

A client ignores a `kind` or a field it does not know. `host.json` gives every field.

| Kind | Who gets it | What it says |
|---|---|---|
| `login` | the new connection | `version`, `commands`, `open`, `taken`, `pc_names`, `asset_bundle`, and for the GM `token` and `pack` |
| `claimed` | the claiming player | `actor`, `token`, `round_index`, `world_time`, and `scrollback` or `missed_messages` and `is_missed_truncated` |
| `released` | the releasing connection | the PC or GM claim is released |
| `presence` | the GM | `actors_present` after a claim starts or ends |
| `refused` | the sender | `code` and, when the refusal names something, `detail` |
| `queued` | the sender and the GM | `intent`, `actor`, `verb`, `target` |
| `say` | every claim that hears it | `from`, `from_name`, `to`, `text`, and for the GM `recipients` |
| `round` | every claim | `round_index` and `world_time` of one round that was no empty tick, and for the GM its `report`: `player_verbs`, `changed_keys`, `rolls`, `dice`, `show_effects`, `refused` and `is_engine_habits_only` |
| `attempt_outcome` | the player who rolled | `outcome`: `success`, `partial` or `miss` |
| `status` | the GM | the reply to `status`: the world time, the queue, who is present and where every actor is |
| `actor_view` | a player, or the GM on `perceive` with an actor `scope` | what one actor can see |
| `area_view` | the GM | the reply to `perceive` with an area `scope`: `area`, `name`, `description`, `exits`, `actors`, `items`, `meters` and `gm_notes` |
| `world_view` | the GM | the reply to `perceive` with the `world` `scope`: `world_meters` and `areas` |
| `text` | a player | `text`: one text a rule shows that player |
| `changes` | a player | `viewer` and `changes`: the changes one round showed that player |
| `help` | the asking player | `commands`, each with `id`, `target`, `names` and `scope` |
| `map` | the asking player | `areas`, each with `area`, `name` and `exits` |

### view

`viewer` is the bare actor id. `area` is the area the viewer is in, shaped like a `map` area: its id as `area`, the pack's `name` for it and the `exits` the viewer sees there. `position` is the viewer's tile as `[x, y, elevation]`, and `rotation` is the way they face: `n`, `ne`, `e`, `se`, `s`, `sw`, `w` or `nw`. `actors` holds everyone in the area, the viewer included, each with its `id`, `name`, `position` and `rotation`. Each item's `name` is the pack's name, and `description` is the area prose. Each exit has its `id`, the `name` a player reads for it, the `tile` an actor stands on to take it, where it goes as `area` and `area_name`, and whether it is `locked` for the viewer now. `notes` are the notes left to the viewer and those lying in their area. Each note has its `id`, the actor ids it addresses as `to`, an optional `area`, and `text`. `items` lie in the viewer's area, one entry for each `tile` an item lies on. `items_carried` are the items the viewer holds, and `equipment` maps each equipment slot in use to the id of the one of them equipped there. Each is left out when there is none. `meters` are the viewer's own, without hidden ones, and each has the pack's `name` when its row gives one. `world_meters` are the world's meters whose pack row says `hidden: false`, at their current values, so a player who comes back sees them. `area.exits` is left out when the area has none. `nearby` holds the areas those exits go to that the viewer's `map` knows, each as a `map` area with the exits seen there, and is left out when there is none. `busy` says what keeps the viewer busy and until when, and is left out when they are free: `chanting until tick 1300` on a timed action, read from its verb, and `recovering until tick 1300` in a cooldown. A busy player may still send a verb, and it is refused `BUSY`, except `cancel` (see [Verbs](#verbs)).

<!-- example: player-view -->
```json
{
  "seq": 2,
  "payload": {
    "kind": "actor_view",
    "viewer": "rowan",
    "area": {
      "area": "docks_shop",
      "name": "Docks Shop",
      "exits": [
        {
          "id": "docks_shop.docks_street",
          "name": "Docks Street",
          "tile": [2, 0],
          "area": "docks_street",
          "area_name": "Docks Street",
          "locked": false
        },
        {
          "id": "stairs",
          "name": "stairs",
          "tile": [2, 0],
          "area": "mira_rooms",
          "area_name": "Mira's Rooms",
          "locked": true
        }
      ]
    },
    "position": [2, 0, 0],
    "rotation": "s",
    "description": "The shop faces the water. Tins sit in a row. Oil is on the shelf.",
    "actors": [
      {
        "id": "aldric",
        "name": "Aldric",
        "position": [4, 1, 0],
        "rotation": "s"
      },
      {
        "id": "rowan",
        "name": "Rowan",
        "position": [2, 0, 0],
        "rotation": "s"
      }
    ],
    "notes": [],
    "items": [
      {
        "id": "lamp_oil",
        "count": 4,
        "tile": [2, 0],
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

Each claimed PC's player gets, in order: the `round`, an `attempt_outcome` for each of their own rolls, a `refused` for each of their own intents the round refused, a fresh `actor_view`, a `text` for each text a rule shows them, and a last `changes` with every change that player may know. The `round` reads as in [Rounds](#rounds). A player is told their own meter changes and the world's shown ones, not another actor's, even in the same area, and never a flag change. They are also told the items, area and equipment of each actor in their area and the notes they may read. A modifier or busy change is not sent: neither has a wire value yet. An empty `changes` is not sent.

`changes` holds one object per change, in key order, not the order the round made them, and the client writes the sentence. `component` names what changed, as an open set: `meter`, `item`, `area`, `equipment` and `note` today, and a client ignores one it does not know. `entity` is whose it is as a rule's `of` names it: an actor id, `area:<id>`, `story:<id>` or `world`. `entity_name` is that actor's, area's or story's name, and is left out for the world. `entry` is which one of the entity's, such as the meter or item id, or the slot for `equipment`, and is left out when the entity holds one, as with `area`. `entry_name` is the item's name for `item`, the meter's name for a `meter` whose row gives one, or for `area` the name of the area moved to, and is left out otherwise. `before` and `after` are the values as JSON writes them: a number for a meter or an item count, text for an area or the item in a slot and `true` for a note. Either is left out when there was none, as with a meter that did not read. What lies on a floor and where an actor stands in their area are not in `changes`, since the `actor_view` before it shows both, so `spook play` reads the take below as `You gained the Lamp oil.` `spook play` words only meters, items and areas, so a move reads like `Your area is now Docks Street.`, and prints nothing for the rest. An NPC's roll or refused habit sends no player message.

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
      {"component": "item", "entity": "rowan", "entity_name": "Rowan", "entry": "lamp_oil", "entry_name": "Lamp oil", "before": 0, "after": 1}
    ]
  }
}
```

## Limits

- A client message is at most 8 KiB. A longer one is `LINE_TOO_LONG` and the connection stays up. One over 64 KiB closes the connection with no reply.
- A connection that sends no message for 10 seconds after the login is closed, even if it sends pings.
- A player connection may send 5 messages a second, bursting to 10. A message past that waits on its own connection, and other connections are not slowed.
- Each connection queues at most 512 messages and 64 KiB for sending. A client that stops reading is dropped like any closed connection, and other connections keep their messages.
- The reconnect window is five minutes. A claim whose connection stays gone past it is released, and the GM hears a `presence` without it.
- The GM claim has the same reconnect window. Released after it, the GM claim is free for the next GM, and the host console says `gm claim released`.

## Errors

A refusal is a `refused` payload, and the connection stays up. `detail` is there only when the refusal names a thing: the locked text, the unaffordable id of a verb, or the tile to stand on.

| Code | What the client should do |
|---|---|
| `SESSION_FULL` | Stop. Three PCs are claimed. Try again only after a claim is released. |
| `GM_TAKEN` | Stop. Another GM connection holds the GM role. Try again only after it is released, or after the reconnect window runs out once it drops. |
| `PC_TAKEN` | That PC is held. Claim another. |
| `CHOOSE_PC` | Claim one of the PCs in the login's `open`. An empty `open` means none is free. |
| `SCHEMA` | Fix the message: its shape, its command, or its arguments. |
| `NOT_IN_SPEC` | The verb has no rule that applies, its target or the actor in a say's `to` is not in sight, or the claim was released or never held. |
| `LINE_TOO_LONG` | Send a message under 8 KiB. |
| `UNSCOPED_PERCEIVE` | Send `perceive` with `scope` set to `"world"`, `{"area": "<id>"}` or `{"actor": "<id>"}`, with a bare actor id. |
| `ACTOR_MISMATCH` | That actor is a player's, or the verb is not this actor's. |
| `NO_EXIT`, `CANT_AFFORD`, `MISSING_ITEM`, `NOT_EQUIPMENT`, `BUSY` | The verb was not queued. `BUSY` clears when the character is free. |
| `NOT_AT_EXIT` | The exit is on another tile. Move to the one `detail` names, as `x,y`, and travel again. |
| `NOT_ADJACENT`, `OUT_OF_BOUNDS`, `BLOCKED`, `OCCUPIED`, `TOO_STEEP` | No actor can go to that tile from here: it is more than one step away, off the grid, blocked, taken by another actor, or too high to climb. Name another. `OCCUPIED` is also an area with no open tile to arrive on. |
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

## Compatibility

- A client ignores a payload `kind` and a field it does not know.
- Spookery is pre-release, so the protocol keeps one shape. A breaking change bumps `version`, replaces the recorded session and keeps no alias for the old shape.
- The login announces `version` and the commands.
- Version 2 broke version 1 once, on purpose: clocks left the wire with world clocks. `clocks` left `actor_view` and `resume`, `pause` left `status`, `PAUSED_CLOCK` left the refusal codes, and `view.status` became `view.cant_act`. `view.world_meters` was added. The session recorded against version 1 was replaced by one recorded against version 2.
- Version 2 dropped one field before any release, on purpose: `CHOOSE_PC` no longer lists the open PCs in `detail`, since the hello's `open` already does, so `detail` is always a string. The version stayed 2 because no build had shipped.
- Version 2 renamed two things before any release, on purpose, when game time became ticks: an exit's `minutes` became `ticks`, and the changed key `live_acts_this_hour` became `live_acts_this_window`. The recording took the docks pack's new `pack_rev` with them. The version stayed 2 because no build had shipped.
- Version 2 renamed one more thing before any release, on purpose, when the engine stopped counting days: the changed key `idle_acts_today` became `idle_acts_this_window`, and `cant_act` names where a journey ends as `until tick N`, not a clock time. The recording took the docks pack's new `pack_rev` with it. The version stayed 2 because no build had shipped.
- Version 2 narrowed one field before any release, on purpose, when every move got one start and finish: `cant_act` now means the viewer can't send a move at all, and being busy moved to the new `busy`. A walk's line moved with it. The version stayed 2 because no build had shipped.
- Version 2 narrowed `status` before any release, on purpose: `pack` is now required, so a GM client no longer allows for a host that leaves it out. The version stayed 2 because no build had shipped.
- Version 2 renamed the command fields before any release, on purpose, so a client body is named by `kind` like a server body: a client body's `word` became `kind`, and the `words` of `hello` and `help` became `commands`. The command names did not change. The recording took the new names with it. The version stayed 2 because no build had shipped.
- Version 2 respelled eight changed keys before any release, on purpose, so every key is `<collection>_<component> <id> <entry>`: `modifier` became `actor_modifier`, `exit_open` became `place_exit_open`, `actor_known_fact` became `actor_known_facts`, `actor_wielded` became `note` became `world_note`, and `last_act_round`, `idle_acts_this_window` and `live_acts_this_window` took the `actor_` prefix. The recording took the new keys with it. The version stayed 2 because no build had shipped.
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
- Version 16 broke version 15 once, on purpose, so the GM can read one place or the whole world and not only what one actor sees: the `as` of `perceive` became `scope`, which is `"world"`, `{"place": "<id>"}` or `{"actor": "<id>"}`. It also added the replies `place_view` and `world_view`, and renamed the `view` reply `actor_view`. There is no alias for the old key. The session recorded against version 15 was replaced by one recorded against version 16.
- Version 17 broke version 16 once, on purpose, so the pack's text for the GM and each place's staging have separate names: `pack.gm_notes` in `status` became `pack.gm_brief`, and each place's GM-only staging is `gm_notes` in the `place_view` of `perceive`. There is no alias for the old key. The session recorded against version 16 was replaced by one recorded against version 17.
- Version 18 broke version 17 once, on purpose, so the pack goes to each GM connection once and not in every `status`: `pack` left `status`, and a GM connection's hello now holds it. The session recorded against version 17 was replaced by one recorded against version 18.
- Version 19 broke version 18 once, on purpose, so the first message is called what it is and an actor can equip several items: `hello` became `login`, and `wielded_item` became `equipment`, a map of equipment slot to item id in `actor_view` and a `component` with an `entry` in `changes`. `NOT_A_WEAPON` became `NOT_EQUIPMENT`. It also added `asset_bundle` to `login`. There is no alias for the old names. The session recorded against version 18 was replaced by one recorded against version 19.
- Version 20 broke version 19 once, on purpose, so the wire says area, as the glossary does: `place`, `places` and `place_name` became `area`, `areas` and `area_name`, `place_view` became `area_view`, the scope of `perceive` and the `to` of a speech became `{"area": "<id>"}`, an entity id `place:<id>` became `area:<id>`, a changed key's prefix `place_` became `area_`, and `target` in `help` and `status` says `area`. The `scenes` of the asset bundle's index became `meshes`. There is no alias for the old names. The session recorded against version 19 was replaced by one recorded against version 20.
- Version 21 broke version 20 once, on purpose, so an actor stands on a tile of an area and never between two. `actor_view`'s `position` became `area`, and its `position` is now the viewer's `[x, y, elevation]`, beside a new `rotation`. `visible_actors` and `actor_names`, and `actors` and `actor_names` in `area_view`, became one list of `actors`, each with its `id`, `name`, `position` and `rotation`. An exit's `path` became `id`, it gained `tile`, and it lost `ticks`. An item on a floor gained `tile`, and what lies on a floor left `changes`. A verb's target kind `path` became `exit`, and `tile` is new. The changed key `actor_position` became `actor_area`, `area_item` became `area_floor_item`, and `path_flag` went. `NOT_AT_EXIT`, `NOT_ADJACENT`, `OUT_OF_BOUNDS`, `BLOCKED`, `OCCUPIED` and `TOO_STEEP` are new codes, and the asset bundle's index gained `grids` and `max_climb`. There is no alias for the old names. The session recorded against version 20 was replaced by one recorded against version 21.
- Version 22 broke version 21 once, on purpose, so rounds run on a heartbeat and nothing waits for the GM. The `commit` command, its `committed` reply and `waiting_on` in `status` left the wire. The GM's `round` gained `report`, which holds what `committed` did and the new `player_verbs`, and an empty tick sends nobody a `round`. There is no alias for the old names. The session recorded against version 21 was replaced by one recorded against version 22.
- Version 22 added `hold_ticks` to `queue`, `held_until` to an entry of `actors` in `status` and `is_engine_habits_only` to `report`, and the version stayed 22 because each only adds.
- The recorded session must still replay. Each message it got must still arrive at that connection, in order, with every field it had and the same value. New kinds and fields may come between. Only `seq`, which a new kind moves, and `token`, which each host mints, may differ.
- The journal and refusal codes stay strict: `spook verify` fails on a code it does not know.
