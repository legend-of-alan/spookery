# Style guide

Naming, logs and output conventions for Spookery code.

## Comments

- **No plain comments.** Rust source has no `//` or `/* */` comments, except the `// repeats module: <reason>` marker from [Naming rule 8](#naming). Doc comments (`///` and `//!`) say what an item does and what it guarantees its callers, never why a workaround exists or why odd behavior is fine. If code needs explaining, fix the code.

## Logs and output

**Output** is what a command is for: what `spook` shows a player, a GM, a pack author or the operator of `spook run` so they can play, run the game or fix a pack. Game text, refusals, the error a command exits with, the `spook check`, `status` and `verify` reports, the AI GM's `listening` and warning lines, the `spook agent-eval run` line for each trial, the `spook agent-eval compare` table and its warning lines, and the host console are output. Output has fixed wording that tests check, and no log setting changes it.

A **log** is everything else: a `tracing` event that records what the program did, read only to find out why it behaved as it did. Turning logs off never costs a user information.

- **The test.** If `RUST_LOG=off` would hide something a user needs, it is output. A line a user can do nothing with except report it is a log.
- **Where logs go.** `spook run`, `spook ai-gm` and `spook play` in its window write their logs to `logs/<command>-<time>-<pid>.log` under the directory they were started in, and `spook run` prints that path on stderr once its pack is open. `spook agent-eval` logs to `logs/agent-eval-<time>-<pid>.log` and prints that path on stderr too. `spook ai-gm` and `spook agent-eval` also write their spans beside their log, as `logs/ai-gm-<time>-<pid>.spans.jsonl` and `logs/agent-eval-<time>-<pid>.spans.jsonl`, one JSON line per span when it closes, with the span's fields in `span`, its parents in `spans`, and `time.busy` and `time.idle` in `fields`. Every other command logs to stderr. Logs never go to stdout and never under a pack's `state/`.
- **Spans.** A span is a timed stretch of work that holds the spans and events inside it. `spook ai-gm` and `spook agent-eval` export their spans over OTLP, HTTP and protobuf, only while `OTEL_EXPORTER_OTLP_ENDPOINT` is set, and the standard `OTEL_*` variables set the endpoint, headers and timeouts. The exporter sends spans without the events inside them, follows no redirect, and needs `https://` for any collector off this machine, since its headers often carry a key. An exporter that cannot start, such as one whose endpoint it cannot parse, logs one warning that never echoes the endpoint, and the log and span file carry on. The exporter sends its last batch on exit within 2 seconds, and a shutdown that runs out of time logs one warning. A batch the collector refuses logs nothing. A Ctrl+C exit skips that send, and the span file still holds every span that closed. Libraries make spans and events, and only `spook` installs a subscriber. Spans are `info`, so `RUST_LOG` filters them like events, and they carry ids, codes, counts, the world time and model names only. Their attribute names follow OpenTelemetry where it has one, as the span table below lists.
- **Only the terminals print.** `spook`'s `main.rs`, the `spook play` and `spook gm` terminals (`client-ui/terminal.rs`, `client-ui/gm.rs`) and the engine bench (`engine/benches/`) write to stdout and stderr. Other crates hand their output to a writer or callback the caller passes in: `spookery_host::Config::out` for the host console, the AI GM's `report`, the `report` of `spookery_agent_eval::run` for each trial's line, and the `report_warning` of `spookery_agent_eval::compare::run`. Output never goes through `tracing`, and a log never stands in for output.
- **Refusals and errors are output.** Logging one again at `warn` or `error` would report it twice. If it lacks its cause, such as the disk error behind `STORE_IO`, log the cause at `debug`.
- **Logs never copy the game record.** The tape holds what was said and the journal holds what each round did. A log names a round, a connection or a command by its id. It never carries speech, effects, dice, views or message payloads.
- **Logs never carry secrets or prompts.** No key, claim token, model prompt or model reply text, at any level.
- **No flag sets the log level.** `RUST_LOG` is the only setting, and `spook` reads it once. Spookery has no `-v` or `-q`. A command that someday shows more or less output decides that itself, and never reads or sets the log level.
- **Fields, not formatted text.** Write `tracing::info!` with its crate path and keep the default target, which is the module path. Fields are ids and codes (named by Naming rule 17, so `actor_id`, `conn_id` and `command_id`), counts, and `elapsed_ms`. A field that copies a wire or save name keeps that name, such as `world_time`, except that an id field keeps its `_id` (Naming rule 17).

| Span | Made in | Attributes |
| --- | --- | --- |
| `gm_turn` | `agent/turn.rs` | `spookery.role` (`gm`), `spookery.turn_cause` (`Speech`, `QueuedVerb` or `Commit`), `spookery.world_time` (as the agent last read it), `spookery.model_call_count` (when the turn ends) |
| `eval_case` | `agent-eval/lib.rs` | `spookery.case_id` |
| `eval_trial` | `agent-eval/trial.rs` | `spookery.trial_index`, `spookery.outcome` (`done`, `timed_out` or `agent_failed`, when the trial ends) |
| `eval_judge` | `agent-eval/compare.rs` | `spookery.case_id`, and `spookery.trial_index` for a trial pair (a case's variety set has none) |
| `chat` | `model/http_model.rs` | `gen_ai.operation.name` (`chat`), `gen_ai.request.model`, and when the reply has them `gen_ai.usage.input_tokens`, `gen_ai.usage.output_tokens`, `gen_ai.usage.cache_read.input_tokens` and `gen_ai.usage.reasoning.output_tokens` |

| Level | When | For example |
| --- | --- | --- |
| `error` | A fault stopped part of the program, and no output says so. | The game port stopped serving. |
| `warn` | The program worked around a fault or runs degraded, and no output says so. A healthy run logs none. | A journal bundle left open, a torn journal line cut at startup, a model call retried. |
| `info` | One event per thing on an operator's timeline: a claim opened or released, a round committed, a model call. | `round committed round_index=4 state_rev=9 elapsed_ms=3` |
| `debug` | One event per command or reply, for a developer. Never one per message, tick or loop pass. | A command received, a refusal sent, the cause behind an output code. |
| `trace` | Spookery logs nothing here. Dependencies do. | |

With `RUST_LOG` unset or empty, `spook run`, `spook ai-gm` and `spook agent-eval` write Spookery's `info` events and every crate's warnings and errors (`warn,spook=info`) to their file. Every other command writes only warnings and errors (`warn`) to stderr. `RUST_LOG` replaces that default. It takes `EnvFilter` directives, and a target matches by prefix, so `spook` names every Spookery crate and no dependency:

```sh
RUST_LOG=warn,spook=debug spook run pack
RUST_LOG=warn,spookery_model::http_model=info spook ai-gm
RUST_LOG=warn,spookery_engine=debug spook verify pack
RUST_LOG=off spook run pack
```

A `RUST_LOG` that names only targets turns every other target off, so start it with `warn,`. A bare `RUST_LOG=debug` also turns on `rmcp`, which logs every MCP request with its arguments. Tests start `spook` with the environment they run in, so while `RUST_LOG` is set, scenarios that check the stderr of a one-shot command fail. Narrow the run with `--name` first.

## Naming

Default to the [Rust API Guidelines](https://rust-lang.github.io/api-guidelines/checklist.html) (casing, `as_`/`to_`/`into_` conversions, getters, constructors, typed units and the rest), with these exceptions and additions:

1. Choose names that let a human newcomer follow a file top to bottom from its names and types alone, and easily trace the code without already knowing its implementation.
   A short name is useful only when its meaning is clear where it appears. Review names from the caller's perspective, not the author's.
2. Types are nouns and functions are verbs. A word that can be either a noun or a verb is a noun in types and fields, and a verb in function names. Function names carry a verb first, then its object or modifier, the way std writes `sort_unstable`. When the module name is the verb, as in `wait`, a function name skips it and starts with the object or modifier, so `wait::until`, not `wait::wait_until`. Callers write it with its module, never a bare `until`. Type names end in a noun. `run` is always a verb. It is never a module, a type, or a field. When the module name already names the job, its main entry point is `run`. Free functions, and anything that does work, use a real verb. Methods that only return a field stay a plain noun, for example `session.world()`. A method that only returns a field never takes `get_` (C-GETTER). A keyed lookup into loaded data is `get_<thing>`, a bare `get` when the receiver or module already says what's fetched, or a typed `get::<T>()` as the ECS stores do (the [glossary](../GLOSSARY.md)'s Get, Find and Resolve entries).
   Ask "a value of this type is a ___". If the answer is a noun, that noun is the name, so not `Evaluated` but `Verdict`. A past participle or adjective is a name only for an enum variant that is a state or past event of its enum's noun (`Cow::Borrowed`, `Bound::Excluded`, `ErrorKind::TimedOut`), for the type a same-named method returns (`Iterator::copied()` returns `Copied`), or under rule 15.
   A past participle or adjective is not a function name (`suffixed`, `parsed`), except an adapter that copies a std name, such as `cloned` or `copied`. So not `suffixed(path)` but `add_suffix(path)`.
3. Borrow words from Rust, std, the crates we use and this codebase before inventing new ones. If std says `try_lock`, say that. A name that belongs to std, rmcp, ratatui, serde or tokio keeps its spelling.
4. No vague words. A name says what the thing shows, sends, reads or refuses.
5. Two names that look alike must do alike jobs. One action gets one word wherever it happens, as commit does, and one word never covers two actions.
6. Use game terms like tick and round only in the sense [game terms](GAME-TERMS.md) gives them. Game time is ticks, and a batch of work is a round. A bare game-time number carries the suffix `_ticks`. Minutes and hours are real time, or the time the client shows.
7. A type that carries messages between layers, such as a request, reply, event or queue half, says in its doc comment which two layers it connects. Similar names get that comment, not a rename.
8. Don't repeat the module name inside a name. A name that is the module name, such as `query::Query`, is fine. CI checks the files a PR touches. A `// repeats module: <reason>` marker is allowed only when the name is a true import of an outside library's name, or a name deliberately copied from a well-known library's API so readers who know that library recognize it, for example Bevy's `QueryData` and `QueryFilter`. Put it at the end of the item's line, or on the next line when rustfmt moves it there.
9. A comment shouldn't have to explain a name. If it does, fix the name.
10. Names collide only within one namespace, so `tokio::fs` and `std::fs` are fine. When a name exists in two namespaces anywhere in the project, a `use` keeps the path prefix (`fs::read`, never a bare `read`).
11. Fix a bad name in the code you touch, even if it is older than your change. A rename-only commit changes no logic and updates the docs that mention the name.
12. Prefer a typed unit such as `Duration`, which carries its own unit. A bare number carries the unit as a suffix, such as `_secs` or `_bytes`.
13. Name a module after the protocol or job it handles. No name is a metaphor. Say `mcp`, not `door`.
14. End a stream with `None` and report a failure with `Err`. Don't add `Eof` or `Unreadable` variants for them.
15. A name that mirrors a tool or wire name uses that exact name, such as `HostPayload::Queued` for `queued`, except that an id keeps its `_id` (rule 17).
16. Use one word per wire concept across docs, code and flags. The player side is the game port everywhere.
17. An identifier is `id` or ends in `_id`, whatever type backs it (a `String` today, a typed or interned id later). `name` is only ever text a player reads. Nothing else is called a name, and an id never stands in for a name or a name for an id. A map, set or lookup is keyed by id, never by name: code that starts from a name a player typed resolves it to an id first. Keys in the pack, wire and save drop the suffix when they read clearly without it (`to`, `place`, `path`), and the Rust field keeps `_id` with `#[serde(rename = "...")]`. An outside format's keys keep their spelling, such as the `name` that OpenAI and MCP tool calls use for a tool's id.
18. Every lifetime, single or one of several, has a name of at most 3 letters that says what it borrows, for example `'w` for the component store, `'s` for system state, `'d` for the pack's defs, `'r` for the round, `'de` for deserializer input, and `'out` for output. Generic `'a` and `'b` are for non-specific wrappers such as a collection or a plain borrow. Names that std or well-known crates already use keep their spelling even if they are longer (`'static`, and `'scope` and `'env` from `std::thread::scope`). Use `'se` only when a lifetime actually borrows a serializer; serde's `Serialize` has none. A single type parameter is `T`, or a usual letter (`K`/`V` for a map key and value, `E` for an error, `F` for a closure, `I` for an iterator, `C` for a component, `D`/`S`/`A` for serde, and Bevy's `Query` `D`/`F` for data and filter). Several type parameters, or one whose meaning is not obvious, get a short meaningful name (`Lock` for a pack lock, `Conn` for a connection, `Payload`, `Id`, `Seen`).
19. Treat the root [GLOSSARY.md](../GLOSSARY.md) as a guide: use an entry's term for its concept, and add an entry in the same PR when you name a new one. Add one only when two words could be confused, or a word needs one fixed meaning. A word under an entry's _Avoid_ must not replace that term for that concept. It is fine with another meaning.
20. Question words (why, what, when, where, who, how, which) are fine in the pack and in the serde types that parse it at the pack edge, which is only `crates/engine/loader/rule_list/schema.rs`. Past the edge, prefer a plain noun. Rust `where` clauses are fine.
21. A bare `path` is a map link, and a file on disk ends in `_path`, `_file` or `_dir`. A key path inside a pack file, such as `rules[0].when`, is `key_path`. The MCP session is `mcp_session`. A token says which, such as `claim_token`.

Items in the guidelines that only matter for a published library, such as stability and future-proofing, don't apply yet.

### Module-scoped names

The default at a use site is one module level. Two or more is acceptable if there's a good reason to use more. Fewer than one requires strong justification.

`Kind`, `Args` and `Error` are type names written only with their module, as in `divergence::Kind`, `intent::Args` and `journal::Error`. Call sites write the module path, and a `use` brings in the module.
