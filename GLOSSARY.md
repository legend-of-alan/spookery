# Spookery

This glossary gives the one word each concept gets in code and docs, and the words not to substitute for it. [Style guide](docs/STYLE-GUIDE.md) Naming rule 19 says how to use it, and [game terms](docs/GAME-TERMS.md) explains the game's words for players and pack authors.

## Language

### Entities and the world

**Entity**:
A game object with **components**, as in Bevy, where an [Entity](https://docs.rs/bevy_ecs/0.20.1/bevy_ecs/entity/struct.Entity.html) is only an id.
_Avoid_: owner, carrier, holder, bearer, held

**Component**:
Plain data on an **entity**, as a Bevy [Component](https://docs.rs/bevy_ecs/0.20.1/bevy_ecs/component/trait.Component.html) is, with at most one value of each component on an entity.

**Entity kind**:
What an **entity** is: **actor**, **area**, story or world.
_Avoid_: collection, type

**KINDS**:
The **entity kinds** a **component** may be on.

**Parent**:
Any composition other than an **entity** and its **components**.
_Avoid_: owner, holder, carrier, bearer

**Spawn**:
Make an **entity** exist from its **def**. `spawn_empty` makes an entity id exist with no **components** and no def data.
_Avoid_: create

**Despawn**:
Take an **entity** out, with every **component** on it.
_Avoid_: destroy, delete

**entity_ids**:
The ids of the **entities** that exist, as the **save** lists them.
_Avoid_: alive, spawned

**Start value**:
A **def** field that **spawn** copies into the **save**, which owns it from then on. Not a rule's `start:` block.
_Avoid_: starting value

**Shared value**:
A **def** field read through its id and never copied.
_Avoid_: static field

**Actor**:
An **entity** that acts, such as a player character or an NPC.
_Avoid_: character, creature, person

**Area**:
An **entity** an **actor** can be in.
_Avoid_: place, room, location, site

**Area mesh**:
The `.glb` file a graphics client draws an **area** with, as `mesh` in the area's file.
_Avoid_: scene

**Grid**:
Every **tile** of one **area**, as `grid` in the area's file paints it. It belongs to the **def**, so play never changes it.
_Avoid_: map (what a player's `map` command shows)

**Tile**:
One square of a **grid**, with an elevation, **collision layers** and tags.
_Avoid_: cell, square

**Collision layer**:
What a **tile** blocks: `movement`, `sight` or `projectiles`. The engine fixes the list.

**Position**:
A **tile**'s `x` and `y`. Packs and the wire say `tile` where a line names a tile and `position` where it says where an **actor** stands. The wire adds the tile's elevation to a `position`.
_Avoid_: location, coordinates

**Rotation**:
The way an **actor** faces, one of eight.
_Avoid_: facing, direction

**Transform**:
An **actor**'s **position** and **rotation** in their **area**, as Bevy's Transform is. The area is a **component** of its own.

**Exit**:
A way out of an **area**, one way only, from one of its **tiles** to a tile of another area. It is part of the area's **def**, not an **entity**.
_Avoid_: path, door, link

**Floor item**:
A count of one **item** lying on a **tile**. What an **actor** carries is an item.
_Avoid_: stock, loot

**GM brief**:
The pack's tone, narrative style and story goal for the GM, as `gm_brief` in `pack.yaml`.
_Avoid_: GM notes

**GM notes**:
Staging for one **area** that only the GM reads, as `gm_notes` in the area's file. A `note` is text an **actor** reads.
_Avoid_: GM brief

**Item**:
An object the pack defines in its own item file, with a name, tags and rules.
_Avoid_: thing, stuff, inventory

**Equipment**:
An **item** that names an **equipment slot**, so an **actor** who holds it can equip it. An actor's equipment is what they have equipped.
_Avoid_: gear, wielded item

**Equipment slot**:
Where an **actor** equips one **item**: `legs`, `body`, `head`, `weapon` or `accessory`, in the order rules on equipment are tried. All but `accessory` are drawn, in that order. The engine fixes the list, so a pack cannot add one.
_Avoid_: gear slot, layer

**Asset**:
A file only a graphics client uses: an **area mesh**, or a sprite sheet or portrait that the asset manifest names.

**Asset bundle**:
All of a pack's **assets** as the one file the host serves and a client caches, named by its hash. It is not a journal bundle, which holds **lines**. In journal code and docs a bare "bundle" is a journal bundle, and in asset code it is an asset bundle.

**Meter**:
A number an **entity** carries, such as health.
_Avoid_: stat, counter, gauge, attribute

**Flag**:
A yes-or-no value an **entity** carries.

**Modifier**:
A temporary addition to one **actor**'s **meter**, which expires after its ticks.
_Avoid_: buff

**Tick**:
The only unit of game time.
_Avoid_: clock

**Heartbeat**:
The **host**'s one timer for rounds. It fires every `heartbeat_ms` while a player holds a PC or a verb is queued, and every `round_every_real_seconds` while nobody holds a **claim**.
_Avoid_: wake timer

**Empty tick**:
A round with a player present that ran nothing and changed nothing but the clock. It stays in memory, so nothing is journaled and no **message** is sent.
_Avoid_: no-op round

**Quiet round**:
A round that gave the GM nothing to narrate: it changed only act counts and **holds**, rolled nothing, showed no text and refused no verb. The **host** sends it, unlike an **empty tick**, but it starts no GM turn. A **notable** entry is one that keeps a round from being quiet.

**Factor**:
One part of a habit's **score**: a weight, and the **conds** under which it counts.
_Avoid_: modifier, bonus

**Score**:
The sum of the weights of a habit's **factors** whose **conds** hold. An NPC runs the habit with the highest one.
_Avoid_: utility, priority

**Hold**:
What keeps an NPC from its habits, so that it acts only on verbs the GM queues, until the GM releases it. The GM's `queue` sets and ends it. An NPC that is busy is on an action or its cooldown, held or not.
_Avoid_: pause, freeze, lock

### Sessions and the wire

**Session**:
An open pack, with its root, queue and lock.
_Avoid_: table

**Instance**:
A **session**'s world and the **defs** the world is read against.

**Campaign**:
One world's play, from its first **save** until that save is removed. It lasts across every **session** and host restart.
_Avoid_: save (a **save** is the live world file)

**Campaign memory**:
What the model GM keeps from earlier rounds of one **campaign**, in files the engine never reads. It is not the journal or the session tape, which hold what happened in play.
_Avoid_: session memory (a **session** ends when its pack closes)

**Rollback**:
What a world needs from its live state to run a round and undo it: the entity id and kind types, the report type, the **WorldAccess** key, Progress, and the undo histories. The `Save` type is the game's, not the rollback's.

**WorldAccess**:
The value that opens a Reader or a Writer to a world, which only the game module builds. Not Bevy's Access, which tracks what a query reads and writes.

**Host**:
The program that serves a **session** to its clients.
_Avoid_: server

**Command**:
What a client asks the **host** to do.
_Avoid_: operation, order

**Verb**:
What a player plays.
_Avoid_: act

**Intent**:
A queued **verb** or habit.
_Avoid_: proposal, order

**Source**:
Where an **intent** came from.
_Avoid_: origin

**Stage**:
One step of a round, such as pick or start.
_Avoid_: phase, beat

**Claim**:
The right to play a **role**, kept by one client.
_Avoid_: seat, table

**Connection**:
An open network link to the **host**.

**Reconnect window**:
How long the **host** holds a **claim** after its **connection** drops, so the player or the GM can come back with its token.
_Avoid_: grace period

**Settle window**:
How long an idle model GM keeps reading after the first thing that starts a turn, so that speech and rounds close together share one turn, as `SETTLE`.
_Avoid_: debounce, delay

**Role**:
A player character, or the GM, as `Pc` or `Gm`. A player claims a PC.
_Avoid_: seat

**Play**:
What a player or the GM does in a game, and the `spook play` command that joins it as a PC. The engine's own work is a **commit** or a **run**, so no engine, host or client function takes this word.

**Message**:
One wire text.
_Avoid_: packet, frame

**Payload**:
What a **message** carries.
_Avoid_: body

**Audience**:
Who a speaker addresses, as in `to: Audience`: the **session**, an **area** or one **actor**.
_Avoid_: listener, hearer

**Tape line**:
The stored form of one speech on the session tape. It is not a journal **line**. The model GM's observation also lists the text a rule showed as tape lines.
_Avoid_: record

**Recipient**:
Who actually gets a **message**, as in `recipient_ids`.
_Avoid_: audience

**Notify**:
Send a **message** to its **recipients**.
_Avoid_: deliver, delivery

**Show**:
Put text, a view or changes in front of a viewer. The client decides how to present it. A rule's `show` effect shows fixed text to the actors its `to` names.
_Avoid_: narrate, tell

**Plain**:
Unstyled output only, as in `spook play --plain`.

### Packs and rules

**Def**:
What the pack says about one thing.
_Avoid_: Descriptor

**PackDefs**:
The whole loaded pack, from the pack files: every **def** and the **rules**.
_Avoid_: canon

**Yaml**:
The typed YAML of one pack file. A part of it ends in Yaml, as in CondYaml.
_Avoid_: Doc

**Schema**:
The shape a pack or save file must match, named by the `schema:` key it opens with. A loader holds it as **Yaml** types.

**Rules**:
The list of rules.
_Avoid_: Table

**File**:
The pack file a rule lives in.
_Avoid_: owner, rel

**File location**:
A line and column in a file, written `file_location`.
_Avoid_: line_column, spot

**Scope**:
What a rule is attached to: a **verb**, **area**, **item**, cast or story.
_Avoid_: owner

**Perceive scope**:
What a GM's `perceive` reads: one **actor**'s view, one **area** or the whole world, as in `PerceiveScope`. A rule's **scope** is a different concept.
_Avoid_: viewer (only an actor scope has one)

**Rule kind**:
Whether a rule fires on a **verb**, a habit or a **change**, as a rule's `Kind` and `kind`.
_Avoid_: when (past the pack edge)

**Effect**:
A checked edit to the world, produced from an **intent**, which names the rule that made it, when a rule did.
_Avoid_: mutation, modification, update

**Change**:
One **row** a round changed, with its value before and after, which a change rule fires on.
_Avoid_: mutation, modification, update

**Move**:
The **effect** that puts an **actor** on a **tile**, in their **area** or another. A pack's `move` **verb** is the one that takes a single step with it.
_Avoid_: walk

**Cond**:
A pack's true-or-false test, as in a rule's `if`.
_Avoid_: condition

**Mention**:
An **entity**, **actor**, **item** id or `target` key that a rule's or exit's lines name, as written and before it is **resolved**.
_Avoid_: reference, named

**Variable**:
A value in a pack number that **eval** reads at runtime, from live state or the rule's own lines, such as a **meter** or a `let:` id.
_Avoid_: reference

**Constant**:
A value in a pack number that is fixed when the pack loads, as in `eval_constant`.

**Attempt**:
A pack's dice test, as in the pack's `attempt:` key, with a `Roll` result.
_Avoid_: check

**Entry**:
One thing in a list or map.
_Avoid_: item

### Checks and failures

**Check**:
Compare fixed data, such as a pack, **save**, journal or input, against a fixed rule, at load or at runtime.
_Avoid_: validate, checker

**Lint**:
One **check** that a pack's files must pass.

**Eval**:
Resolve live values, then compute or judge a pack's expression or **cond**, as in `roll_number` and `eval_all`. An **agent eval** is a different concept.
_Avoid_: evaluate

**Agent eval**:
Run frozen **cases** through a model agent, such as the model GM, and score what it did, so one agent setup can be compared with another. It is not an **eval**.
_Avoid_: GM eval (agent evals cover more than the GM)

**Case**:
One frozen situation that an **agent eval** runs: a world to start from and what the players say.
_Avoid_: scenario (a scenario is a feature scenario under `crates/*/tests/features`)

**Judge**:
The model call, made in both orders, that picks the better of two **trial** transcripts, or two sets of them, on each dimension of the judge prompt. A side wins a dimension only when both orders pick it, and the judge's verdict is `unsure` when they disagree. A pick is one order's choice on one dimension, a verdict is what both orders' picks add up to, and a decision is a pair's or set's verdicts with the two reasons.
_Avoid_: grader, scorer

**Trial**:
One pass of one **case**, one of the N repeats an **agent eval** makes of it, from a fresh copy of the case's pack.
_Avoid_: run, round, turn (each already means something else)

**Verification**:
Replaying the journal against the **save** and its **checkpoints**, and playing its recorded rounds again under the pack files to compare them with the journal. Its verb is verify, as in `spook verify`.
_Avoid_: rules check, re-run

**Divergence**:
A journal line or round that did not play the same way again in a **verification**, named by its `state_rev` and round, with what differed.
_Avoid_: failure, mismatch

**Diagnostic**:
One finding that a **check** or **lint** reports, with its **severity**.
_Avoid_: problem, diag, diags

**Severity**:
Whether a **diagnostic** is an error or a warning.
_Avoid_: error (as a severity)

**Refusal**:
The answer that an **intent** or **command** may not happen.
_Avoid_: reject, deny, fail, detail

**Reason**:
Why something was refused or flagged.

**Kind**:
What category something is, as in `divergence::Kind`, where a **reason** says why something was refused or flagged. [Module-scoped names](docs/STYLE-GUIDE.md#module-scoped-names) says how to write it.

**Code**:
The number or enum that names a **reason**, never a string.

**Fault**:
A failure underneath the engine, such as a disk or fsync failing. A fault causes an **error**, and neither is a **refusal**.

**Injected fault**:
A test-only **fault** set to fail the next fsync or removal of a file.

**Error**:
The value code returns for a **fault** or a bad input, a Rust `Err` or a **Reason**.

**Span**:
A `tracing` span: a timed stretch of work that holds the spans and events inside it, written to the span file and exported over OTLP when asked. Its attribute names follow OpenTelemetry where it has one. A run of rounds, lines or ticks is a stretch or a range, not a span.

### The journal and the save

**Save**:
The live world file.

**Commit**:
Make a round, a **line**, a **save** or a wire write final.
_Avoid_: seal, settle

**Guard**:
The value that holds a lock until it is dropped.

**Line**:
One entry of the journal.
_Avoid_: record

**Bundle position**:
Where a reader has come to in a bundle: the `state_rev`, round and presence the next **line** follows. It is not an actor's **position**.

**Change line**:
A **line** that holds the **rows** its rounds or its migrate changed.

**Row**:
One key of the **save**, such as `meters.briar` or `round_index`, and its value.
_Avoid_: delta

**Diff**:
The **rows**, and the entries of rows, that differ between two **saves**, as a **change line** stores them.

**Pending line**:
The rounds a **session** has played and not yet **committed**. An **empty tick** is not one of them.

**Checkpoint**:
A journal **line** that stamps a durable copy of the world, and the file that holds that copy.
_Avoid_: snapshot, mark

**Latest checkpoint ref**:
The newest **checkpoint**'s `state_rev` and hash, kept so startup can skip older bundles.

**Pack version**:
The pack files a stretch of rounds ran under, named by their `pack_rev` and kept beside the journal so those rounds can be played again after the files change.
_Avoid_: snapshot, old pack

**Verified ref**:
The last **line** a **verification** passed.

**Open bundle**:
The journal bundle the next **line** goes to, each line deflated against the lines before it.
_Avoid_: live bundle, uncompressed, plain

**Text hash**:
The 16-hex Blake2s of a **line**'s stored text without its newline.

**Checksum**:
The 16-hex hash an **open bundle**'s line stores of its text hash and the **save** hash it reaches.
_Avoid_: state checksum

**Closed bundle**:
A bundle that ends in a **checkpoint**, gzipped.

**Tip**:
The newest **line** of the journal.
_Avoid_: head

**Base**:
The **save** the replay starts from. A trim makes the checkpoint that ended the last bundle it removes the base. A **meter**'s base is a different concept.

### Verbs in code

**Fork**:
Write a new pack directory holding the pack's files and the **save** the world had after an earlier round, with an empty journal, so a rule can change and play go on, or a copy be kept, without touching the original. **Rollback** is the undo inside one round, not this.
_Avoid_: clone, branch, restore

**Trace**:
Print what a stretch of past rounds was given and showed as text, one event per line of output, with the rule that produced each **effect** and the **rows** each round changed. The event words are round, intent, refusal, effect, dice, step, row, entry and note. Trace is output a person asked for, not a log and not the `trace` log level.
_Avoid_: log (a log is what `tracing` writes)

**Handle**:
Act on a **message** or event that arrives.
_Avoid_: on_, receive_

**Handler**:
What **handles** a **message** or event. A stored handler is written `handler()`.
_Avoid_: hook

**Call**:
Make a request to an outside API or model. Std's `Fn::call` is exempt.
_Avoid_: invoke

**Run**:
Execute our own code, including a **check** or a **verification**.
_Avoid_: invoke

**Start**:
The first end of a stretch, such as a bundle, a round, a file or a timed action.
_Avoid_: begin

**End**:
The last end of a stretch, such as a bundle, a round, a file or a timed action.
_Avoid_: finish

**Init**:
Set up a singleton, or a value after it is created.
_Avoid_: initialize

**Poll**:
One non-blocking try for a ready value, as in std and tokio `Poll`.

**Wait**:
Loop until a condition holds, as in `wait::until`.

**Read**:
Take bytes, **lines** or state as stored, with no **compile** step, as in `save::file::read_bytes` or `read_meter`.

**Load**:
**Read** if needed, then **parse** and **compile** into the engine's loaded form.

**Parse**:
Turn text into a typed value, such as pack YAML or JSON into its typed source form.
_Avoid_: decode

**Compile**:
Turn the typed source form into the engine's loaded form.

**Build**:
Assemble any other value, as a builder does.

**Emit**:
Turn a value into text in a format such as YAML or JSON.
_Avoid_: convert, dump, encode

**Write**:
Put bytes or text into a file or stream.
_Avoid_: convert, dump

**Render**:
Turn a value into the text a person reads.
_Avoid_: convert, dump

**Encode**:
Turn a value into a byte format. JSON and YAML use `to_json`, or **emit**.

**Decode**:
Turn a byte format back into a value. JSON and YAML use `from_json`, or **parse**.

**Get**:
Fetch by key from loaded data, as `HashMap::get` does. [Naming rule 2](docs/STYLE-GUIDE.md#naming) says how to spell one.
_Avoid_: lookup

**Find**:
Return what matches a predicate.
_Avoid_: search, locate, scan

**Resolve**:
Turn a name into an id.
