# Engine guarantees

This page states what the engine promises. The feature files test those
promises. Where this page and the feature files disagree, the feature files win.

A tick is a unit of game time. A round is one batch of intents, settled
together.

Field names are in the [pack reference](pack-reference.md). Socket bytes are in
the [protocol](protocol.md).

## One writer

A round commit and a migrate each bump `state_rev`. Migrate stores a new hash of
the pack files: `pack.yaml` and the files under `world/`, `cast/`, `rules/` and
`story/`. Claiming or leaving writes nothing. A GM `say` is speech. A round
runs the players' queued intents first, then the GM's, then habits. While a player
holds a PC, rounds run on a heartbeat of real time and wait for no one. A round
with a player present that ran nothing and changed nothing but the clock is an
empty tick: it stays in memory, with no journal line, no checkpoint, no message
and no write lock.
The next round that is not empty carries the clock past it. A round with no
player present is always journaled. A restart resumes from the last journaled
round, and idle catch-up counts real time from there. A call off the GM menu is
refused, so a connection cannot patch the save by naming a tool. No GM command
writes a row or a roll: the GM queues verbs, and the engine checks each intent
and rolls every die, so the GM cannot set a roll. Speech goes on the tape and
leaves the journal, the clock and the notes alone. When a pack file no longer
matches the save, a round is refused and writes nothing until migrate stores
the new hash. `save.yaml` is written at a checkpoint, not on every commit. One
process writes a pack at a time.
`spook run`, `spook round` and `spook migrate` each hold `state/.pack.lock` for
as long as they have the pack open, and a second one is refused with
`COMMIT_CONFLICT` and writes nothing. Crash recovery runs when a writer takes
that lock: a torn last line in the open bundle is cut off, an open bundle whose
checkpoint is already stored is closed, a stray temp file is removed, and the latest
checkpoint is put back in a `save.yaml` that is missing, does not parse, holds
another line's `state_rev` in the form the engine writes, or differs from the
checkpoint only in values that the migrate line after it sets.
Any other hand edit of `save.yaml` stays. A write also holds `state/.pack.rw.lock` while it
writes. `spook status` only reads. It holds a shared lock on that file
while it builds the world and reads the journal, so it waits out a write in
progress and never sees a round or checkpoint halfway written. It does not
take `state/.pack.lock`.
Apart from creating an empty `state/.pack.rw.lock` when it is missing, it
writes nothing under `state/`, and it leaves a running host's commit alone.
`spook fork` and `spook trace` read the same way, and write nothing in the pack they read. The
new pack `spook fork` writes holds only the pack's files, its assets included, and one
`state/save.yaml`, and that save keeps its `world_id`.
`COMMIT_CONFLICT` means only that the lock is held. A disk that refuses a write,
a flush, a rename or a read is `STORE_IO`, and a journal line that no longer
matches the state it should reach is `JOURNAL_DIVERGED`. The connection that sent the line gets that
code. A journal append that fails is cut back off the bundle, unless the disk
also refuses the cut, so the failed round leaves no record and the next commit
writes that round index only once.

Tested in `features/game_port/one_gm_and_three_players.feature`,
`features/rounds/a_line_waits_for_the_gm.feature`,
`features/host/the_ai_gm_plays_through_model_failures.feature`,
`features/speech/speech_appends_and_does_not_play_a_round.feature`,
`features/commit/migrate_fits_the_save_after_an_edit.feature`,
`features/commit/a_crash_leaves_nothing_half_written.feature`,
`features/commit/status_and_verify_read_between_writes.feature`,
`features/fork/spook_fork_writes_the_world_at_a_round.feature`,
`features/trace/spook_trace_prints_past_rounds.feature`,
`features/host/one_writer_per_pack.feature`,
`features/host/store_failures_name_their_reason.feature`, and
`features/replay/save_reads_name_their_reason.feature`.

## Replay

What the journal proves: a host can verify its own world against engine
regressions and accidental damage, such as a row with a changed value or a
missing line. The journal's hashes are unkeyed, so whoever runs the host can
rewrite its files and work the hashes out again, and no hash reaches a player,
so they give a player no proof of a roll. The engine being the only writer is
what stops the GM setting a roll, as [One writer](#one-writer) says.

The journal is a run of bundle files. The first line of a bundle states the
`state_rev` and `round_index` it starts at, and each later line follows from the
one before it. Verification refuses a gap or a repeat in `state_rev` across the
bundles, so a missing or swapped bundle fails. A line removed or reordered
inside a bundle no longer reaches its checksum in the open bundle, or the
checkpoint that ends a closed bundle. The open bundle (`.frames`) stores each line deflated
against the bundle so far and nothing else, so the format holds no built-in
dictionary, with a 16-hex checksum of the line's text hash and the save
hash it reaches. A line that does not read is named by its number and the
`state_rev` and round before it. Closed bundles (`.jsonl.gz`) stay as
gzip-compressed JSONL with no checksums, and each one is proved by the
checkpoint that ends it. An open bundle whose checkpoint matches
`save.yaml` is closed on the next open or the next commit, and the next round starts a new bundle. If `save.yaml` or
the gzip does not land, the round stays committed and the engine logs a
warning. The next commit writes that checkpoint and then starts a new
bundle. An open copy beside a complete gzip is removed. `save.yaml` is the latest
checkpoint, taken every `checkpoint_every` journaled rounds and migrates (100 when the pack omits it;
the scenario "A pack that does not set checkpoint_every checkpoints every 100
rounds" in `features/replay/the_journal_repairs_and_verify_finds_edits.feature` pins it). Between
checkpoints the current state is the journal replayed from that checkpoint. A
missing `save.yaml` is rebuilt from the bundles. History is not removed,
unless the host sets `--trim-after N`: then each checkpoint removes whole
closed bundles, oldest first, while the closed bundles left hold at least N
rounds, and makes the checkpoint that ended the last one removed the base.
Bundles live in `state/journal/` as `bundle-NNNN.frames` and
`bundle-NNNN.jsonl.gz`, and checkpoint files in `state/checkpoints/`.
Replay starts from the base save, `state/journal/base.yaml`. The newest
checkpoint's `state_rev` and hash are kept in
`state/journal/latest_checkpoint_ref.json`, so startup can skip older bundles.

Each journal line records the save rows its rounds changed, such as
`meters.briar`, with `null` for a row they removed, or for a store of nested
entries only the entries that changed, and each round's intents and a 16-hex
hash of what it showed (its effects, refusals, dice and memories). `spook trace` rebuilds
what past rounds showed by playing them again, with
the rule behind each effect, which the hash leaves out. A row or a
presence value the reader can work out from the line before is left out. A line holds
`commit_every` rounds (1 when the pack omits it), and a session also commits
its line when it closes. Replay puts each line's rows in and checks each open-bundle
line's checksum. It runs no rule, so a journal replays under any pack files.
Full verification (`spook verify`) replays the journal once from the base and
checks every closed bundle's checkpoint file against its checkpoint record. Quick
verification (`spook verify --quick`)
checks that no line is missing and replays only the latest bundle from the
checkpoint it starts at. Startup uses that same checkpoint and the open bundle, and does not open a
closed bundle. Verify names the line and the first save line that
differs when a line's rows do not reach its hash. An edit to a row in a closed bundle fails
verification, at the line whose rounds no longer play the same way again or at
the checkpoint the rows no longer reach. A removed, reordered or swapped closed
bundle fails at the missing line or the checkpoint after it. A closed-bundle
edit that changes no row, such as an edited intent, fails only when verify plays
that round again, so not in a stretch the current pack no longer plays. An edit in the open bundle names the
`state_rev` and round whose check it breaks, and the bundle. A journal nobody
edited passes verify. Verify leaves the pack
unchanged, apart from an empty lock file, and a commit waits while it reads.

The journal keeps each pack version it ran under in `state/pack_versions/`, with
each distinct file content stored once, so `spook trace` plays each round under the
files it ran under. A version is stored when a writer opens the pack and when migrate
commits. A store that fails is logged and stops nothing, and the next open tries
again. The manifest is written last, so a crash leaves a version whole or not stored.
A version that is missing, or whose files do not hash to its `pack_rev`, counts as not
stored, and its rounds print a note in place of what they showed. A trim removes each
version that neither the base nor a line past it names.

Verification also plays the rounds again under the pack files and compares
the hash of what each round showed and each line's rows with the journal. That covers the
rounds since the last line that moved `pack_rev`, and runs only while the pack
files hash to the tip's `pack_rev`. A session runs it when it closes, opening a
pack runs one a crash missed, and the `spook run` host runs one on the host's
thread at each checkpoint. A verification that passes records the line it reached in
`state/journal/verified_ref.json`, and the next one starts after it. One that
fails prints `verification failed: state_rev S round N` on the host console, or
from `spook round`, with the row that differs, or that what the round showed
differed, and play goes on. One the host cannot run prints
`verification not run` and the reason on the host console. One that
fails on open is reported when the pack opens. Full
verification plays the rounds again from the last line that moved `pack_rev`
and refuses a difference with `JOURNAL_DIVERGED`. It says
`rounds A-B were not played again: the pack changed after them` for the rounds before
that line, and `rounds A-B were not verified` for rounds past the last verification
that ran under pack files that have since changed. Each roll keeps its own dice. An
unrelated roll in the same round does not move them, and verification reproduces
them. Two verbs that target each other in one round each roll once, against
their own rule's `success_at`. A number in a rule can roll dice, an attempt's `total` and an NPC habit's effect among them. Those faces derive from the world's
seed and the round, go into the hash of what the round showed, and are shown to the GM. A
save with no seed gets a fresh one the first time the world opens for play, so
each copy of a shipped pack rolls its own dice; writing `seed:` into
`state/save.yaml` pins them. The base save keeps the seed, and verification
rolls the dice again from it. A
rule's dice roll in the order it reads: its `let:` ids top to bottom, then
its attempt's `total`, `success_at` and `partial_at`, then each effect as it
runs. A `let:` id rolls once however often it is read, and an effect that
does not run rolls nothing. A condition's value does not roll; dice there fail `spook check`. A change of who is present, and a migrate between rounds, verify too.
A pack author can edit any pack file while a save exists, and migrate fits that
save to the new pack files. Migrate commits one line with the rows it changed
and no rounds: the new `pack_rev`, each entity it despawns, each meter it adds
or drops, each modifier it drops and each pending action whose rule is gone.
Then it stores the new pack version.
It prints `rounds A-B were not verified` for the rounds no verification can play
again. Migrate may carry a hand edit of the latest checkpoint in `save.yaml`:
the edit goes in the line as rows, and `save.yaml` goes back to the checkpoint.
If the engine stops after the line lands and before `save.yaml` goes back, the
next writer sees that the hand edit is the one the line carries and builds
`save.yaml` again from the journal. `spook verify` also passes before that repair.
A hand edit made while the journal has rounds past `save.yaml` is refused with
`HAND_EDIT`, and migrate writes nothing. Before round 1, migrate builds the
starting save again from the pack and commits it the same way. Opening a pack
whose journal does not replay to its recorded hash is refused with
`JOURNAL_DIVERGED`.

Tested in `features/replay/the_journal_verifies.feature`,
`features/replay/verification_plays_rounds_again.feature`,
`features/digest/the_host_runs_verification.feature`,
`features/commit/migrate_fits_the_save_after_an_edit.feature`,
`features/meters/modifiers_stack_and_expire.feature`,
`features/replay/verify_names_a_malformed_journal_line.feature`,
`features/replay/the_journal_repairs_and_verify_finds_edits.feature`,
`features/round/each_roll_has_its_own_seed.feature`,
`features/rolls/a_rule_stores_a_roll.feature`,
`features/rules/rule_versions.feature`, and
`features/rules/rule_numbers.feature`.

## Visibility

A player reads a note only when it is left to that character or lies where
they stand, and never sees a flag. Dice faces,
an attempt's among them, go to the GM. The player hears success, partial, or miss, and does not see those faces. An NPC's roll sends
the player no roll line. Host status shows the host-only trace. The journal
keeps a hash of each round's effects, not the effects, so status plays the
rounds since the last line that moved `pack_rev` again to list them, and lists
none while the pack files differ from the tip's `pack_rev`. The player's
view leaves that trace out. An area lists only its own stock.

Tested in `features/game_port/one_gm_and_three_players.feature`,
`features/rolls/the_player_sees_success_and_the_gm_sees_faces.feature`,
`features/rolls/an_npc_rolls_its_own_attempt.feature`,
and `features/digest/status_is_the_host_view.feature`.

## Ordering

A later verb sees what an earlier verb in that round already changed. One
refused effect rolls the whole rule back, a change rule's too, and a refusal
rolls back only its own intent. A rule lands every effect it writes, however
many. A verb's attempt rolls when the verb lands, after the gate admits it
and its start cost is paid. So the attempt reads what earlier verbs that round
changed, a verb the gate refuses then rolls no dice, and a roll whose effects
are refused is not reported as a success. An attempt's `success_at`
that fails to evaluate refuses that verb with its error, and the rest of the
round lands and commits. A verb pays the cost of the rule picked for it when the
round starts, even when an earlier verb that round changed which rule its verb would pick. An area's verb rule beats the shared rule. A cast
member's verb rule is picked by naming them while they share the actor's area,
and a bare verb never reaches it. A rule for any verb on an equipped item beats the
target's, the area's and the shared rule, so an equipped weapon's attack beats the
shared attack. When two slots both have one, the first of `legs`, `body`, `head`,
`weapon` and `accessory` wins. With nothing equipped, the shared attack runs. Typing a
full rule id is refused and the save stays put. Among the GM's intents, and among habits, a note
addressed to someone present runs before a wait, even if the wait was queued first. So does a
travel through an exit into a claimed PC's area. An NPC runs habits with or without a player in its
area: the one with the highest score among those that can run, and on a tie the one the
seed picks, the same again in verification. An NPC the GM queued a verb for runs no habit
that round, and one with no habit that can run waits. The GM can hold an NPC. A held
NPC's current action still ends, then it runs no habit in any round, live or idle, until the
GM releases it. The save keeps the hold, the journal keeps the GM's hold and release, and
verification applies them again. The GM can
queue a habit too, and a GM-queued habit is checked the same as one the engine runs, so a
habit that adds to a meter its area does not
carry is refused either way and sets nothing. A round, live or idle, starts at most 12
intents: the players' first, then the GM's, then habits in the intent slots left. It
refuses only the intents past that limit `BUDGET`, however many flags, meters and memories
the others write and however many NPCs act.

Tested in `features/habits/an_npc_runs_its_highest_scoring_habit.feature`,
`features/round/a_rules_effects_are_all_or_nothing.feature`,
`features/round/a_round_has_room_for_every_intent_up_to_its_limit.feature`,
`features/round/a_broken_success_at_refuses_one_verb.feature`,
`features/round/a_verb_pays_the_rule_picked_when_the_round_starts.feature`,
`features/game_port/a_round_refusal_names_the_gap.feature`,
`features/rules/rules_live_with_their_scope.feature`,
`features/rules/a_gm_queued_habit_is_judged_like_the_engines.feature`,
`features/items/items_are_real.feature`, and
`features/habits/habits_by_world_time_and_presence.feature`.

## Triggers

A change rule fires in the same round that makes its watch true, and not again
while the watch stays true. Change rules run right after each action starts and
after each one ends, so a flag set twice in one round fires its watcher
twice, and a rule can refuse a later action in that round. The depth limit
counts the passes after each action. Arrival fires a rule on that area, including an
author teleport. A meter that crosses the watched line can set a flag in that
round. An arrival that also meets a flag can set a flag and move a world
meter in that round. Two rules that set each other's flags stop at depth 4, and the round
still commits. Check warns when change rules set each other's watched
values. A show or note on a change rule that can reach a viewer who cannot
see that change is rejected. A change rule may roll. Verify reproduces that
roll, and it passes after a round that fired a change rule. A world flag or world
meter change fires each watching rule once, whoever is in the session, with no one as
its subject, so check refuses `self` and `here` in that rule. Its show with
no `to` reaches every player present.

A shown text reaches each actor it names. An actor in another area does not
see a text addressed to the area. An exit a flag reveals shows up for an actor
once that actor carries the flag, and for everyone once the world does. A world
flag can be set, and a rule that watches it fires once. Each viewer gets their
own change summary. The GM sees every change. The GM also reads, in its report of
the round, each text a rule's `show` effect sent to claimed players, once per round
with who got it, for its client to present, and every verb a
player or the GM queued that the round refused. Tick counters stay with the GM. An
item change on an actor is seen by the players in their area, and what lies on a floor is in each view of that area. A message is seen only by the people allowed to see it.
Entering and leaving are seen by the players in the area left, the players in
the area entered, and the mover. Another actor's busy status, items, or
equipment is seen by the players in the same area. No player sees a flag
change, their own or the world's. Verify passes after rounds that fired these
rules.

Tested in `features/rules/triggers.feature`,
`features/rules/change_rules_fire_after_each_action.feature`,
`features/rules/triggers_show_the_area_what_happened.feature`,
`features/rules/a_world_change_rule_runs_once.feature`, and
`features/host/a_round_returns_its_output.feature`.

## Meters

A meter lives on the entity whose file declares it: every actor for
`rules/meters.yaml`, one actor for a cast file's `meters`, and the world for
`world/meters.yaml`. A world meter is saved once, so every rule that names
`of: world` reads and writes the same value, and its change rules fire once per
change, whoever is in the session. The world and an actor may each carry a meter of one name, and
`of` picks which. Check refuses a cast meter whose id `rules/meters.yaml` or
another cast file already has, and a rule whose fixed `of` names a meter that
entity does not carry.

An actor's meter change is told to that actor only, not to a player in the
same area. A world meter is hidden from players unless the pack shows it. A
shown one is told to every player, and its current value is in each view, so a
player who comes back sees it. The GM sees every meter change. A rule
that should wait for a player in the session says so in its `if`.

Tested in `features/meters/meters_belong_to_their_entity.feature` and
`features/meters/the_debt_waits_while_no_player_is_in_the_session.feature`.

## The save holds what exists and every start value

An entity exists because it was spawned, whatever it is, and the save lists
it in `entity_ids`. Spawn copies every start value of its def into the save, and
from then on only the save counts: a pack edit to a start value, such as a
meter's `base`, reaches only entities spawned after it. Every meter a spawned
entity carries has a row. An actor with no action state reads as one that has
not acted, and a write that brings it back takes that row off. After round 1,
migrate spawns nothing, despawns each entity the pack no longer defines, and gives a row to each meter the pack newly gives an entity. Any
actor, area, story or the world may carry any flag, and a `flags` list starts
an entity with some. Check warns about a flag a condition or an exit's
`revealed_by` names that no rule or flags list sets and no save holds.

Tested in `features/meters/meters_belong_to_their_entity.feature`,
`features/commit/migrate_fits_the_save_after_an_edit.feature`,
`features/meters/stories_and_areas_carry_meters_and_flags.feature` and
`features/check/spook_check_explains_a_broken_pack.feature`.

## Modifiers

A modifier adds the sum of its stacks to one actor meter and writes nothing to
the meter's offset. Each application is one stack with its own magnitude, up to
the modifier's `max_stacks`, which is 1 when the pack leaves it out. At the cap,
an application whose absolute value is larger than the weakest stack replaces
it, and a weaker or equal one changes no stack. The modifier has one clock.
Every application, a tie included, sets the end to now plus the smaller of the
ticks left plus its `ticks` and the longest `ticks` applied so far, this one
included. When the world reaches the end, the modifier expires and every stack
goes at once. Different modifiers on one meter add up. A player sees a modifier
change on their own actor only, and not one the pack hides. Replay gives the
same journal, and migrate drops a modifier the pack no longer defines or now
defines on another meter. Check refuses an integer `ticks` or a `max_stacks`
below 1, a modifier of a meter no actor carries, and an effect that names a
modifier the pack does not define. A `ticks` read below 1 at play refuses the
effect.

Tested in `features/meters/modifiers_stack_and_expire.feature` and
`features/rules/rule_numbers.feature`.

## Travel

Every area is a grid of tiles, and every actor stands on one tile of one area.
Play never puts two actors on one tile, or one on a tile that blocks `movement`. A
`move` takes one step to an adjacent tile and turns the actor that way. It is
refused off the grid, onto a blocking or taken tile, between two blocking corners,
and up more than the pack's `max_climb`, each with a code of its own.

An area's exits are in its own file, each on a tile and each one way. `travel`
from another tile is refused `NOT_AT_EXIT`, naming the tile. A missing exit and a
locked exit change nothing. A locked exit shows its locked text. An exit is
locked while its `if` does not hold for the actor who takes it, read each time, so
one actor's key opens it for that actor alone. A hidden exit the traveller does
not know stays off the view and `help`. An exit reads as its own name, or else as
the name of the area it goes to. A player names it by its id or name, or by that
area's id or name, and a word two exits answer to is refused `AMBIGUOUS_NAME` with
both exit ids.

A traveller arrives in the round the travel ends, on the exit's `to_tile`. When
someone stands there, they land on the nearest open tile, always the same one for
the same world. An exit adds no time, and a rule's `cost.ticks` keeps the actor in
their area until it ends. The lock is read as such a travel starts, and the actor
must still stand on that same exit's tile as it ends, in the area it started in. A
teleport lands the same way. Travel to an area with no open tile is refused
`OCCUPIED`.

A `within`, `line_clear` or `tile_tag` condition reads the grid as it is when the
rule is checked, and is false across areas. A clear line between two tiles of the same
elevation is clear both ways.

A round advances the pack's `live_ticks_per_round` while a PC is claimed (1 when the
pack omits it), and `idle_ticks_per_round` with none (60). An earlier
end is applied first. A busy PC's action ends in the round that reaches its tick, and
the heartbeat brings that round without anyone acting.

Tested in `features/travel/moves_and_travel_follow_the_grid.feature`,
`features/travel/travel_follows_an_exit.feature`,
`features/travel/a_teleport_lands_on_an_open_tile.feature`,
`features/rules/rules_read_the_grid.feature` and
`features/rules/one_action_lifecycle.feature`.

## Actions

Every verb starts and ends through one path, whether it travels,
teleports or does anything else. A verb is checked when it is queued, by a
player or by the GM, so a busy actor is refused `BUSY` at once and keeps the
turn. It is checked again when it starts, since an earlier verb that round may
have changed the world, and a habit is checked only then. A GM-queued habit is
checked the same as one the engine picks, its `if` included. The start pays
its cost and, unless the rule says otherwise, uses the actor's act. A verb
that takes no ticks ends in the round it starts. A timed one ends in
the round that reaches its tick, and every effect lands then, a teleport
included. After the end the actor stays busy through the rule's cooldown.
A player's view says what keeps them busy and until when.

Tested in `features/rules/one_action_lifecycle.feature`.

## Cancelling an action

A player may cancel their own timed action while it is under way, when its rule
says `cancellable`. The cancel is a verb like any other, played in a round, so
replay sees it. The action is dropped and its actor is free at once. Nothing it
cost comes back, and its end never runs. A cancel with no action under way,
or on a rule that is not cancellable, is refused `INELIGIBLE`, and
the action still lands. No one cancels another's action.

Tested in `features/rules/cancel_own_action.feature`.

## Game time

World time is a count of ticks. A pack may
name cycles in `world/world.yaml`, each with a length in ticks. A `cycle` condition
reads the tick within its named cycle, world time modulo the length, and may
wrap past the cycle's end. The engine runs an NPC's habits until it has 3 idle
acts in a 1440-tick window, or 6 live acts in a 60-tick window, and a round that
crosses the end of a window gives that count back.
Players and the GM see plain ticks, as `until tick 1300`. Check refuses a cycle
length of 0, a `cycle` that names no cycle in `world/world.yaml`, or an
integer bound at or past the cycle's length. A bound read at play outside the
cycle refuses the verb.

Tested in `features/rules/windows_read_the_tick.feature`,
`features/game_port/a_player_knows_the_area.feature`,
`features/check/spook_check_explains_a_broken_pack.feature`, and
`features/rules/rule_numbers.feature`.

## Rules version

The save carries the engine's rules version, and so does the first line of each
journal bundle. `spook run` and `spook verify` refuse a different version. The
refusal prints `RULES_REV_MISMATCH`, and for a save says to start a fresh save.
Saves and journals from older rules are refused, not migrated.

Tested in `features/rules/rule_versions.feature`.

## Failure codes

A refusal names one code, and the refused change is not kept.

`CANT_AFFORD` names the meter the actor cannot pay, and the clock stays put.
`MISSING_ITEM` is using an item the actor does not hold, taking one that is not
on the actor's tile, or dropping one they do not hold. `OUT_OF_RANGE` is a removal that would
pass below zero from a count above zero, and the rest of that rule is not kept.
`NOT_EQUIPMENT` is equipping or unequipping an item with no `equipment_slot`. Equipment
the actor stops holding leaves its slot. `UNKNOWN_VERB` is a
verb the actor does not have. `SESSION_FULL` is a fourth player, and `GM_TAKEN`
a second GM while a GM connection holds the GM claim. `PC_TAKEN` is a claim for
a PC another claim holds, even one whose connection dropped and is still inside
its reconnect window. `ACTOR_MISMATCH` is a GM intent for a PC a player holds,
or a hold or release on any PC.
`UNKNOWN_ID` is a claim by a token no claim holds, such as the token of a claim
the player released, or of one the host released when its reconnect window ran
out. `LINE_TOO_LONG` is a message over 8 KiB, and the connection stays up.
`SCHEMA` is a command the login did not list.
`NOT_IN_SPEC` is a full rule id used as a verb, an address
that is not loopback, or a verb no rule matches, which is refused before the
round so the turn is kept. `INELIGIBLE` is a verb whose rule's `if` does not
hold, or an NPC's habit in a round where an intent the GM queued for that NPC
already landed. `NO_EXIT` is a missing, hidden or
locked exit, and `NOT_AT_EXIT` one on another tile. `NOT_ADJACENT`, `OUT_OF_BOUNDS`,
`BLOCKED`, `OCCUPIED` and `TOO_STEEP` say why an actor cannot go to a tile.
`BUSY` is an intent from a busy actor.

Check's codes for a broken pack are `SCHEMA`, `NOT_IN_SPEC`,
`PACK_REV_MISMATCH`, `TRIGGER_LEAK`, and `WARNING`. A warning alone does not
fail `spook check`.

Tested in `features/rules/rules_live_with_their_scope.feature`,
`features/items/items_are_real.feature`,
`features/round/a_rules_effects_are_all_or_nothing.feature`,
`features/game_port/one_gm_and_three_players.feature`,
`features/game_port/a_claim_comes_back_with_its_token.feature`,
`features/game_port/a_gm_claim_is_released_once.feature`,
`features/limits/the_listener_bounds_input.feature`,
`features/loopback/only_loopback_binds.feature`,
`features/replay/verify_names_a_malformed_journal_line.feature`,
`features/travel/moves_and_travel_follow_the_grid.feature`,
`features/check/spook_check_explains_a_broken_pack.feature`,
`features/rules/rule_versions.feature`, and
`features/rules/a_failed_condition_says_the_player_cannot_do_it_now.feature`.

## Assets

The engine reads no asset while it plays, and saves and journals hold ids only. So
swapping an asset under a campaign leaves `pack_rev` as it was, and the save loads and
verifies with no migrate. The host serves a pack's assets as one file named by its
hash, to loopback clients only. It refuses to start when an asset is unusable, or when
the asset manifest, an area's mesh or an actor's sprite sheet is missing. A client that
caches the file under its hash downloads it once.

Tested in `features/game_port/a_packs_assets_are_served_by_hash.feature`,
`features/commit/migrate_fits_the_save_after_an_edit.feature`, and
`features/check/spook_check_explains_a_broken_pack.feature`.

## Bounds

The host binds loopback only. Any other address is refused before the pack opens,
and the pack is unchanged. A player line with no end, a first message that never
ends, and an HTTP body over the size cap are refused. The save stays, and
another player can still claim a PC. Invalid text from a player is refused, and
that player can still play. A flood from one player does not stop another's
round. A player who stops reading is dropped, and the other keeps receiving
messages. The model client does not dial when a setting is missing.

Tested in `features/loopback/only_loopback_binds.feature`,
`features/limits/the_listener_bounds_input.feature`, and
`features/host/the_ai_gm_plays_through_model_failures.feature`.

## The area

A player arriving in an area sees its name, the prose they are allowed
to read, who is there and on which tile, and the visible exits with the
tile each is on. The same view lists that player's own meters. A meter marked hidden stays
off it, and so does anyone else's. After a round, the player sees one line of
what changed, built from the change records they are allowed to know. That line
names a meter change and an item gained or lost. An exit not yet revealed to
them stays off the exit list. `look` answers with a fresh view and
does not take a round, and nor do `help` and `map`. The host sends both as
data and the client prints them: `help` lists the commands this player can use
here and now, each with what it takes and what they can name for it, and `map`
lists each area their save says they visited, with the exits they saw there
when they last stood there at the end of a round. Where those exits go and
whether they are locked is read now. A busy player sees what keeps them busy:
`chanting until tick 1300` on a
timed action, and `recovering until tick 1300` in a cooldown. A player names only
what they hold or what that view shows, by its id or by the name they
read, in any case. `help`, the area's items, the exits and the character
picker show names, and an unnamed exit whose id is where it goes shows that
area's name. A name two things in sight share is refused by that name and
takes no round. Anything else reads like an unknown word and takes no round.
A cast member, area or item the pack gives no name shows its id. An unknown
command tells the player to type help.

Tested in `features/game_port/a_player_knows_the_area.feature`,
`features/game_port/the_picker_shows_every_pc.feature`,
`features/game_port/play_shows_readable_text.feature`,
`features/changes/actions_visibly_matter.feature`,
`features/items/items_are_real.feature` and
`features/perceive/the_map_shows_exits_as_the_actor_last_saw_them.feature`.
