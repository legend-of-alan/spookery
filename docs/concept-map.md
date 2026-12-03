# Concept map

A short guide to the word each concept gets, and the words not to substitute for it. Those words must not replace the row's word for that concept. They are fine with other meanings. [Style guide](STYLE-GUIDE.md) Naming rule 19 points here. The [glossary](GLOSSARY.md) still defines game terms for players and pack authors.

The map is exactly as big as it needs to be to tell terms apart and give each a predictable meaning, and no bigger. A big map buries itself, and a small one mixes concepts that should stay apart. Add a row only when two words could be confused, or a word needs one fixed meaning.

## Rules

- One word per action, wherever it happens. Commit covers a round, a record, a save and a wire write. One word never covers two different actions.
- Reuse a word the code has before coining one.
- Avoid metaphors.
- Question words (why, what, when, where, who, how, which) are fine in the pack and in the serde types that parse it at the edge, which is only crates/engine/loader/rule_list/parse.rs. Past the edge, prefer a plain noun. Rust `where` clauses are fine.
- Names that belong to std, rmcp, ratatui, serde or tokio keep their spelling.

## Words

| Use | Don't substitute with |
| --- | --- |
| entity: a game object with components, as in Bevy. component: plain data on an entity. | owner, carrier, holder, bearer, held |
| session: an open pack, with its root, queue and lock. Instance: that pack's world and the defs the world is read against, as in `game::Instance`. | |
| Rollback: what an `ecs::World` needs from its live state to run a round and undo it: the entity id and kind types, the report type, the WorldAccess key, Progress, and the undo histories. `Save` is the game's. WorldAccess: the value that opens a Reader or a Writer to an `ecs::World`. Only `game.rs` builds one. Not Bevy's Access, which tracks what a query reads and writes. | |
| entity kind: actor, place, path, story or world, as entity::Kind. KINDS: the entity kinds a component may be on. | collection, type (for an entity kind) |
| start value: a def field spawn copies into the save, which owns it from then on. shared value: a def field read through its id and never copied. Not a rule's `start:` phase. | starting value, static field |
| spawn: make an entity exist from its def, as `rules::spawn::run` does. `Writer::spawn_empty` makes an entity id exist with no components and no def data. despawn: take an entity out, with every component on it. entity_ids: the ids of the entities that exist, as the save lists them. | create, destroy, delete, alive, spawned (as a name for entity_ids) |
| parent: any other composition | owner, holder, carrier, bearer |
| file: the pack file a rule lives in | owner, rel |
| Scope: what a rule is attached to (verb, place, item, cast, story) | owner |
| pack_defs::rule::Kind and kind: whether a rule fires on a verb, a habit or a change | when (past the pack edge) |
| actor | character, creature, person |
| place | room, location, site |
| position: where an actor is | location |
| move: the effect that puts an actor in a place | location (for the effect) |
| file_location: a line and column in a file | line_column, spot |
| item: a pack item only | thing, stuff, gear, inventory |
| entry: one thing in a list or map | item |
| meter, flag, modifier | stat, counter, gauge, attribute, buff |
| verb: what a player plays | move, act |
| intent: a queued verb | proposal, order |
| command: what a client asks the host to do | operation, order |
| effect, change | mutation, modification, update |
| Cond | condition |
| refusal, with Refusal.message | reject, deny, fail, detail |
| diagnostic | problem, diag, diags |
| fault: a failure underneath the engine, such as a disk or fsync failing. injected fault: a test-only fault armed on purpose, as in `durability::injected_fault::arm`. error: the value code returns for a fault or a bad input, a Rust Err or `Reason`. A fault causes an error. Neither is a refusal. | |
| Reason: why something was refused or flagged. code: a number or an enum, never a string. | code as a string |
| Severity: error or warning | error (as a severity) |
| check: compare fixed data, such as a pack, save, journal or input, against a fixed rule, at load or at runtime. attempt: a pack's dice test, as in the pack's `attempt:` key and `pack_defs::rule::Attempt`, with a `Roll` result. eval: resolve live values, then compute or judge a pack's expression or condition, such as `eval::roll_number` and `cond::eval_all`. lint: a pack rule. verify, verification: replay the journal against the save and its checkpoints, and play its recorded rounds again under the pack files and compare them with the journal, as in `spook verify` and `verifier.rs`. | validate, evaluate, check (for a dice test), rules check, checker, re-run (for verification) |
| audience: who a speaker addresses, as in `to: Audience`: the session, a place or one actor. recipient: who actually gets a message, as in `recipient_ids` and `host::notify_recipients`. | listener, hearer, audience (for who got it), table (for the session) |
| stage | phase, beat |
| message: one wire text. payload: what it carries. | packet, body, frame (as a message) |
| host | server |
| claim: a hold on a role. connection: a hold on a network resource. Role: Pc(ActorId) or Gm. | seat, table |
| Rules: the list of rules | Table |
| notify | deliver, delivery |
| save: the live world file, `state/save.yaml`. checkpoint: a journal record that stamps a durable snapshot of that world, and the snapshot file under `state/checkpoints/`. latest checkpoint ref: the newest checkpoint's `state_rev`, hash and chain, kept in `state/journal/latest_checkpoint_ref.json` so startup can skip older bundles. verified ref: the last line a verification passed, kept in `state/journal/verified_ref.json`. | snapshot, mark |
| open bundle: the journal bundle the next line goes to, `state/journal/bundle-NNNN.frames`, each line deflated against the lines before it. state check: the 16-hex hash an open bundle's line stores of its chain and the save hash it reaches. closed bundle: a bundle that ends in a checkpoint, gzipped as `bundle-NNNN.jsonl.gz`. plain: unstyled output only, as in `spook play --plain`. | live bundle, uncompressed (for an open bundle), plain (for compression) |
| tick | clock |
| source: where an intent came from | origin |
| handle, handler: receiving a message or event. A stored handler is written `handler()`. | on_, receive_, hook |
| call: a request to an outside API or model. Std's Fn::call is exempt. | invoke |
| run: executing our own code, including a check or a verification. | invoke |
| start, end: the two ends of a span, such as a bundle, a round, a file, or a timed action. init: setting up a singleton, or a value after it is created. | finish, begin, initialize |
| poll: one non-blocking check for a ready value, as in std and tokio Poll. wait: loop until a condition holds, as in `wait_until`. | |
| line: one record of the journal. A change line holds the rows its rounds or its migrate changed. row: one key of the save, such as `meters.briar` or `round_index`, and its value. pending line: the rounds a session has played and not yet committed. | delta (for a row) |
| tip: the newest record of the hash-chained journal. base: the save the replay starts from, `state/journal/base.yaml`. Meter base is a different concept. | head (for the journal) |
| commit | seal, settle |
| read: bytes, records or state as stored, with no compile step, such as `journal::read_save` or `read_meter`. load: read if needed, then parse and compile into the engine's loaded form, such as `map::load`. | |
| emit, write, render | convert, dump |
| encode, decode: byte formats only. JSON and YAML use `to_json` and `from_json`, or emit and parse. | encode, decode (for text) |
| parse: text into a typed value, such as pack YAML or JSON into its typed source form | |
| compile: the typed source form into the engine's loaded form | |
| build: assemble any other value, as a builder does | |
| Yaml: the typed YAML of one pack file. A part of it ends in Yaml, as in CondYaml. | Doc |
| Def: what the pack says about one thing. PackDefs: the whole loaded pack, from the pack files. | Descriptor, canon |
| get: a keyed lookup into loaded data, as HashMap::get: `get_<thing>`, a bare `get` when the receiver or module already says what's fetched, or a typed `get::<T>()` as the ECS stores do. Not a field getter, which stays a noun. find: a search by predicate. resolve: a name into an id. | lookup, search, locate, scan |
| mention: an entity, actor, item id or `target` key that a rule's or path's lines name, as written and before it is resolved. | reference, named |
| variable: a value in a pack number that eval reads at runtime, from live state or the rule's own lines, such as a meter or a `let:` id. A constant is fixed when the pack loads, as in `eval_constant`. | reference (for a variable) |

A bare path is a map link, and a file on disk ends in _path, _file or _dir. A key path inside a pack file, such as rules[0].when, is key_path. The MCP session is mcp_session. A token says which, such as claim_token.

Entity and component keep Bevy's meaning: [Entity](https://docs.rs/bevy_ecs/0.20.1/bevy_ecs/entity/struct.Entity.html) is only an id, and [Component](https://docs.rs/bevy_ecs/0.20.1/bevy_ecs/component/trait.Component.html) is plain data, one value of each kind per entity.
