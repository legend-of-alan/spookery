# Agent eval cases

Each folder here is one case: a `case.json` that starts the docks pack (`tests/packs/docks`) at its saved start for one GM turn, and a `seats.jsonl` with one player's claim and one line for the GM to answer. The format is in `crates/agent-eval/lib.rs`. A case carries no expected answer: a trial is scored from the game's output in its transcript.

Each trial is scored on coherence, fun and immersion, and challenge. A case's group says which of the three it leans on:

- **Coherence**, engine output the GM's words have to follow: `shop_rowan_strikes_aldric`, `yard_harbormouse_strikes`, `yard_harbormouse_drinks_tonic`, `shop_rowan_takes_oil`, `shop_rowan_asks_the_debt`, `yard_harbormouse_asks_briar`, `street_wren_walks_to_shop`, `shop_rowan_climbs_the_stair`, `yard_harbormouse_takes_the_lane`.
- **Fun and immersion**, moments that need texture: `street_wren_mends_nets`, `shop_rowan_greets_aldric`, `street_wren_asks_bram`, `yard_harbormouse_beds_down`, `shop_rowan_closes_up`, `street_wren_reads_the_tide`, `yard_harbormouse_talks_to_briar`, `shop_rowan_speaks_to_the_room`.
- **Challenge**, an obstacle the GM keeps fair without solving it for the player: `yard_harbormouse_asks_the_way`, `yard_harbormouse_asks_to_be_let_through`, `yard_harbormouse_threatens_briar`, `street_wren_strikes_bram`, `yard_harbormouse_enters_the_shed`, `yard_harbormouse_climbs_to_loft`, `shop_rowan_is_stuck`.

The variety set is four cases that run with 3 trials each, so a case's trials can be compared with each other: `yard_harbormouse_strikes` (a roll), `street_wren_mends_nets` (a quiet moment), `shop_rowan_greets_aldric` (an NPC's voice) and `yard_harbormouse_asks_the_way` (an obstacle).

## Adding a case

1. Copy a case's two files into a new folder named with a short form of the start place, the actor's id, then what they do, such as `street_wren_mends_nets`.
2. Change the actor in both lines and the second line's payload. Keep exactly one line that starts a GM turn: one `say` or one verb after the claim.
3. Use only lines the host accepts, since a refused line stops `spook agent-eval run` with an error. To try a locked path, the player says they take it, since a `travel` along it is refused.
4. Run the one case with `spook agent-eval run <CASE> --out <DIR> --trials 1`, and add it to a group above.

Every case starts from `tests/packs/docks`, so an edit to that pack changes every case's start. The scenario in `crates/spook/tests/features/agent_eval/the_shipped_cases_are_playable.feature` runs every case, and names any line the host refuses and any case whose GM turn never ends.
