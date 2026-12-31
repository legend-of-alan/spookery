# Agent evals

An agent eval plays frozen cases through the model GM and has a judge model compare two GM setups, such as a prompt before and after a change, or two model ids.

## Running and comparing

`spook agent-eval` is behind the `agent-eval` feature. It reads the model's `SPOOK_GM_KEY`, `SPOOK_GM_URL` and `SPOOK_GM_MODEL` like `spook ai-gm`. To compare two GM setups, play the same cases with each into its own out folder and compare the two:

```sh
cargo build -p spook --features agent-eval --locked
target/debug/spook agent-eval run crates/agent-eval/cases/*/ --out runs/a --trials 3
target/debug/spook agent-eval run crates/agent-eval/cases/*/ --out runs/b --trials 3
target/debug/spook agent-eval compare runs/a runs/b --out comparison.json
```

`run` writes one folder per trial, `<case_id>/<trial_index>/`, holding the GM connection's `transcript.jsonl` and a `result.json` with the trial's outcome. The format is in `crates/agent-eval/lib.rs`.

`compare` has the judge model, the one `SPOOK_GM_MODEL` names, pick the better side of each pair on coherence, fun and immersion, and challenge, and of each case with 2 or more judged pairs on variety, in both orders. A pair is judged when both of its trials ended `done`. A side wins a dimension only when both orders pick it, and the verdict is `unsure` when they disagree. The judge reads each transcript as written, so it sees the game's actual output: the views, refusals, rolls and the lines the players were shown. `compare` makes no GM calls, so after a change to `crates/agent-eval/judge_prompt.md` a rebuild and a second `compare` judge the same out folders again.

The `Agent eval` workflow runs the same steps for two git refs on demand. [CONTRIBUTING](../CONTRIBUTING.md#agent-evals) says what it costs.

## The cases

Each folder in `crates/agent-eval/cases` is one case: a `case.json` that starts from the docks pack's save (`tests/packs/docks`) and says how many GM turns end a trial, and a `seats.jsonl` with one player's claim and one line for the GM to answer. The format is in `crates/agent-eval/lib.rs`.

Each trial is judged on coherence, fun and immersion, and challenge. A case's group says which of the three it leans on:

- **Coherence**, engine output the GM's words have to follow: `shop_rowan_strikes_aldric`, `yard_harbormouse_strikes`, `yard_harbormouse_drinks_tonic`, `shop_rowan_takes_oil`, `shop_rowan_asks_the_debt`, `yard_harbormouse_asks_briar`, `street_wren_walks_to_shop`, `shop_rowan_climbs_the_stair`, `yard_harbormouse_takes_the_lane`.
- **Fun and immersion**, moments that need texture: `street_wren_mends_nets`, `shop_rowan_greets_aldric`, `street_wren_asks_bram`, `yard_harbormouse_beds_down`, `shop_rowan_closes_up`, `street_wren_reads_the_tide`, `yard_harbormouse_talks_to_briar`, `shop_rowan_speaks_to_the_room`.
- **Challenge**, an obstacle the GM keeps fair without solving it for the player: `yard_harbormouse_asks_the_way`, `yard_harbormouse_asks_to_be_let_through`, `yard_harbormouse_threatens_briar`, `street_wren_strikes_bram`, `yard_harbormouse_enters_the_shed`, `yard_harbormouse_climbs_to_loft`, `shop_rowan_is_stuck`.

The variety set is four cases that run with 3 trials each, so a case's trials can be compared with each other: `yard_harbormouse_strikes` (a roll), `street_wren_mends_nets` (a quiet moment), `shop_rowan_greets_aldric` (an NPC's voice) and `yard_harbormouse_asks_the_way` (an obstacle).

## Adding a case

1. Copy a case's two files into a new folder named with a short form of the start area, the actor's id, then what they do, such as `street_wren_mends_nets`.
2. Change the actor in both lines and the second line's payload. Keep exactly one line that starts a GM turn: one `say` or one verb after the claim. Set `gm_turns` in `case.json` to 1. A `say` starts one turn, and so does a verb whose round is not quiet, once that round has run. Don't use a verb whose round is quiet, such as a `wait` or a `move` within the area ([Model GM](HOSTING.md#model-gm)), since it starts no turn and the trial times out. Start the actor away from an NPC with `idle.eligible: true` and habits, whose open choice would start a turn of its own.
3. Use only lines the host accepts, since a refused line stops `spook agent-eval run` with an error (`crates/agent-eval/trial.rs`). To try a locked exit, the player says they take it, since a `travel` through it is refused.
4. Run the one case with `spook agent-eval run <CASE> --out <DIR> --trials 1`, and add it to a group above.

An edit to `tests/packs/docks` changes every case's start. The scenario in `crates/spook/tests/features/agent_eval/the_shipped_cases_are_playable.feature` runs every case, and names any line the host refuses and any case whose GM turn never ends.
