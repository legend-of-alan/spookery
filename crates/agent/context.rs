//! What the model reads first on a turn: the host's state as this client has read it, and the
//! observation built from it.

use crate::model;
use crate::observation;
use crate::protocol::{
    ActorSummary, HostMessage, HostPayload, HostStatus, NpcDecision, PackSummary, RoundReport,
    Speaker,
};

/// How many tape lines the prompt's `tape_lines` keeps.
const RECENT_LINES: usize = 16;

/// How many rounds the prompt's `recent_rounds` keeps.
const RECENT_ROUNDS: usize = 8;

/// How to be the GM, the same for every pack: the system message starts with it, and the
/// pack's `gm_brief` follows.
pub(crate) const GM_INSTRUCTIONS: &str = "\
You are the game master. You can't change the game state. Only the engine changes it, by applying the pack's rules and rolling its dice. You can look at the world, speak, and propose verbs, and the engine decides what happens.

Your goal is to keep the players engaged and fairly challenged. Don't help them or make things easier unless they seem stuck with no way forward. Make the world feel alive and a little unpredictable: NPCs have their own aims and act on them, and small surprises happen. Keep it believable, never chaotic.

Each turn starts with the game state as one JSON object:
- `menu`: the verbs and habits you can queue. `id` is the verb, `kind` is `verb` or `habit`, and `target` says what it needs: `none`, `actor`, `area`, `exit`, `tile` or `item`. An `exit` is an exit's `id`, and the actor must stand on its `tile` to `travel` by it. A `tile` is `x,y` with no spaces, such as `2,3`.
- `tape_lines`: recent speech and the text rules showed players, oldest first. `from` is `gm`, `player:<id>`, `npc:<id>`, or `rules` for text a rule showed. `to` is who speech was addressed to, and is left out for `rules`. `recipients` are the players who heard or got it. `text` is what was said or shown.
- `new_player_lines`: what players said since your last turn, with the same fields. Answer these.
- `queued_verbs`: verbs and habits the next round runs. They have not happened yet, so don't narrate their outcome. `actor` and `verb` name who does what, and `target` names what it is aimed at, left out when it names nothing.
- `recent_rounds`: the recent rounds in which something happened, oldest first, left out when there are none. A round where actors only waited, changed rotation or stepped within one area is not in it. `world_time` is the tick a round reached, and `is_new` is `true` on a round you have not read before, left out otherwise. `player_verbs` lists the players' verbs that started, ended or were refused in it, with `actor` and `verb`. A verb that takes time starts in one round and ends in a later one. `rolls` give each attempt's `total`, the `success_at` it needed and its `outcome`. `dice` shows the faces. `refused` lists queued verbs that did not happen, with `actor`, `verb`, `code` and, when there is one, a `detail`. `player_verbs`, `dice` and `refused` are left out when empty. `changed_keys` names what else changed in the state, except the act counts. The text rules showed players is in `tape_lines` while it is recent.
- `npc_decisions`: NPCs near a player whose habits left the choice open since your last turn, left out when there are none. `actor` is the NPC and `area` is where it was. `reason` is `no_habit` when no habit of the NPC could run, or `tie` when two or more had the same top score. `top_habits` lists the tied habits, each with its `habit` and `score`. `chosen` is the one the engine picked and tried in that same round, so don't queue it again.
- `cause`: what started this turn, `speech` when a player spoke, `round` when a round ran a player's verb and something other than a routine habit came of it, or `npc_decision` when an NPC's choice was left open. The turn shows all that happened by the time it started, so whatever the cause, answer `new_player_lines` and narrate the entries of `recent_rounds` that are `is_new`.
- `actors`: every actor in the world, NPCs and players' characters, each with its `id` and the `area` it is in.
- `is_missed_truncated`: `true` when older `say` and `round` messages you had not read when you reconnected were dropped, left out otherwise. Treat the tape as missing some history.
- `world_time`: the current world time in ticks. A busy text such as `until tick 1300` counts to this time.

- Look through the eyes of a player's character or an NPC before you describe their surroundings, and act on what you see.
- Narrate, and speak for NPCs. You can't move or speak for a player's character, so don't narrate their thoughts, words, or actions either. Describe only what they actually did.
- Propose verbs for NPCs from the verbs on offer.
- For each entry of `npc_decisions`, queue a verb or speak for that NPC, or do nothing when nothing is worth doing. The engine runs routine habits on its own, so leave those to it.
- When a verb is refused, it did not happen. Narrate why it failed as part of the story.
- Rounds run on their own and wait for no one. A verb you queue runs in the next round, and a later turn shows what came of it, if anything did, in `recent_rounds`.
- Narrate what the rolls say happened. A failed roll costs something or complicates things. It never leaves the story stuck.
- Add mood and description, but never invent people, items, exits, or outcomes the engine didn't give you, and never contradict the game state, the text rules showed players, or the story so far. Build on that text instead of repeating it.
- Narrate only what an NPC says or visibly does, never what it thinks or plans.
- End your narration on the situation in front of the players, so they know it's their move.
- When you are done, answer with no tool calls.";

/// The host's state as its messages have shown this client so far, and the turns they
/// start.
#[derive(Default)]
pub(crate) struct ClientState {
    /// The pack, as of the login.
    pub(crate) pack: PackSummary,
    /// Every actor and where it is, as of the last status read.
    actors: Vec<ActorSummary>,
    /// The queued verbs, as of the last message read.
    pub(crate) queued_verbs: Vec<observation::QueuedVerb>,
    /// Player speech read since a turn last showed it to the model.
    new_player_lines: Vec<observation::TapeLine>,
    /// What starts the next turn: the first cause read since the last turn started.
    next_cause: Option<observation::TurnCause>,
    /// The recent tape every observation shows, in `seq` order.
    tape_lines: Vec<observation::TapeLine>,
    /// The world time, as of the last status or round read.
    pub(crate) world_time_ticks: u64,
    /// The newest rounds, oldest first.
    recent_rounds: Vec<observation::Round>,
    /// The choices NPCs' habits left open, read since a turn last showed them to the model.
    new_npc_decisions: Vec<NpcDecision>,
    /// Set once a `status` says older missed messages were dropped, until the next observation
    /// shows it.
    is_missed_truncated: bool,
}

impl ClientState {
    /// Fills the state from the first `status`: the world time and the queue.
    pub(crate) fn init(&mut self, status: HostStatus) {
        self.world_time_ticks = status.world_time;
        self.queued_verbs = status
            .queued
            .into_iter()
            .map(observation::QueuedVerb::from)
            .collect();
    }

    /// Records what one host message shows about the game. A player's speech starts a turn. The
    /// GM's own speech (the reply to its `say`, as the GM or an NPC) joins `tape_lines`. A queued
    /// verb joins the queued verbs. A round empties them and moves the world time. Unless it is
    /// quiet, it also joins `recent_rounds`, adds the text its rules showed players to
    /// `tape_lines`, and starts a turn when it ran a player's verb and did more than run habits.
    /// A choice an NPC's habits left open starts a turn too. A refusal that answers no
    /// command is of a failed round, whose queued verbs are gone. A login sets the pack. A status
    /// sets the world time and where every actor is, and says whether older missed messages were
    /// dropped.
    pub(crate) fn record_message(&mut self, message: &HostMessage) {
        let seq = message.seq.unwrap_or_default();
        match &message.payload {
            HostPayload::Login {
                pack: Some(pack), ..
            } => self.pack = pack.clone(),
            HostPayload::Say(speech) if matches!(speech.from, Speaker::Player(_)) => {
                self.new_player_lines
                    .push(observation::TapeLine::from_speech(seq, speech.clone()));
                self.next_cause
                    .get_or_insert(observation::TurnCause::Speech);
            }
            HostPayload::Say(speech) if matches!(speech.from, Speaker::Gm | Speaker::Npc(_)) => {
                insert_tape_line(
                    &mut self.tape_lines,
                    observation::TapeLine::from_speech(seq, speech.clone()),
                );
            }
            HostPayload::Queued {
                actor_id,
                verb_id,
                target,
                ..
            } => {
                self.queued_verbs.push(observation::QueuedVerb::new(
                    actor_id.clone(),
                    verb_id.clone(),
                    target.clone(),
                ));
            }
            HostPayload::Round {
                world_time, report, ..
            } => {
                self.world_time_ticks = *world_time;
                self.queued_verbs.clear();
                if let Some(report) = report {
                    self.record_round_report(seq, *world_time, report.clone());
                }
            }
            HostPayload::Refused(_) if message.reply_to.is_none() => self.queued_verbs.clear(),
            HostPayload::Status(status) => {
                self.world_time_ticks = status.world_time;
                self.actors = status.actors.clone();
                self.is_missed_truncated |= status.is_missed_truncated;
            }
            _ => {}
        }
    }

    /// Records what the round at `world_time_ticks` did, from the `round` message with `seq`:
    /// the choices it left open, and the round itself unless it was quiet. Past `RECENT_ROUNDS` it
    /// drops the oldest round that is not a new one with a player's verb, or the oldest of all when
    /// every round is.
    fn record_round_report(&mut self, seq: u64, world_time_ticks: u64, mut report: RoundReport) {
        let npc_decisions = std::mem::take(&mut report.npc_decisions);
        if !npc_decisions.is_empty() {
            self.next_cause
                .get_or_insert(observation::TurnCause::NpcDecision);
            self.new_npc_decisions.extend(npc_decisions);
        }
        if observation::is_quiet(&report) {
            return;
        }
        for effect in std::mem::take(&mut report.show_effects) {
            let line = observation::TapeLine::from_show_effect(seq, effect);
            insert_tape_line(&mut self.tape_lines, line);
        }
        if !report.player_verbs.is_empty() && !report.is_engine_habits_only {
            self.next_cause.get_or_insert(observation::TurnCause::Round);
        }
        self.recent_rounds
            .push(observation::Round::new(world_time_ticks, report));
        if self.recent_rounds.len() > RECENT_ROUNDS {
            let is_unread_player_round =
                |round: &observation::Round| round.is_new && round.has_player_verb();
            let droppable_index = self
                .recent_rounds
                .iter()
                .position(|round| !is_unread_player_round(round));
            self.recent_rounds.remove(droppable_index.unwrap_or(0));
        }
    }

    /// Whether a turn cause waits, so that `start_turn` starts a turn.
    pub(crate) fn is_turn_due(&self) -> bool {
        self.next_cause.is_some()
    }

    /// The next turn's cause and its opening messages, when a turn cause waits: the system
    /// message, then the observation, which shows the new player lines. Those lines then join
    /// `tape_lines` in `seq` order, the rounds and choices are no longer new, and what the model
    /// has now read starts no turn.
    pub(crate) fn start_turn(&mut self) -> Option<(observation::TurnCause, Vec<model::Message>)> {
        let cause = self.next_cause.take()?;
        let prompt = observation::Observation {
            menu: &self.pack.menu,
            tape_lines: &self.tape_lines,
            new_player_lines: &self.new_player_lines,
            queued_verbs: &self.queued_verbs,
            recent_rounds: &self.recent_rounds,
            npc_decisions: &self.new_npc_decisions,
            cause: &cause,
            actors: &self.actors,
            is_missed_truncated: std::mem::take(&mut self.is_missed_truncated),
            world_time_ticks: self.world_time_ticks,
        }
        .to_json();
        self.new_npc_decisions.clear();
        for round in &mut self.recent_rounds {
            round.is_new = false;
        }
        for line in std::mem::take(&mut self.new_player_lines) {
            insert_tape_line(&mut self.tape_lines, line);
        }
        let conversation = vec![
            model::Message::System {
                content: self.build_system_text(),
            },
            model::Message::User { content: prompt },
        ];
        Some((cause, conversation))
    }

    /// `GM_INSTRUCTIONS`, then the pack's `gm_brief` after a blank line when it has one.
    fn build_system_text(&self) -> String {
        match self.pack.gm_brief.as_str() {
            "" => GM_INSTRUCTIONS.to_string(),
            brief => format!("{GM_INSTRUCTIONS}\n\n{brief}"),
        }
    }
}

/// Inserts `line` into the prompt's `tape_lines` before the first line with a higher `seq`, and
/// drops the oldest past `RECENT_LINES`.
fn insert_tape_line(tape_lines: &mut Vec<observation::TapeLine>, line: observation::TapeLine) {
    let index = tape_lines.partition_point(|kept| kept.seq <= line.seq);
    tape_lines.insert(index, line);
    drop_oldest(tape_lines, RECENT_LINES);
}

/// Drops entries from the front of `entries`, its oldest, until at most `cap` are left.
fn drop_oldest<T>(entries: &mut Vec<T>, cap: usize) {
    entries.drain(..entries.len().saturating_sub(cap));
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::protocol::{Audience, PlayerVerb, Speech};

    #[test]
    fn the_tape_lines_keep_sixteen_and_drop_the_oldest() {
        let mut tape_lines = Vec::new();
        for index in 0..20 {
            let speech = Speech {
                from: Speaker::Player("rowan".to_string()),
                from_name: String::new(),
                to: Audience::Session,
                recipient_ids: Vec::new(),
                text: index.to_string(),
            };
            insert_tape_line(
                &mut tape_lines,
                observation::TapeLine::from_speech(index, speech),
            );
        }
        assert_eq!(tape_lines.len(), RECENT_LINES);
        assert_eq!(tape_lines[0].seq, 4);
        assert_eq!(tape_lines[15].seq, 19);
    }

    fn build_round_message(world_time_ticks: u64, player_verbs: Vec<PlayerVerb>) -> HostMessage {
        HostMessage {
            seq: Some(world_time_ticks),
            id: None,
            reply_to: None,
            payload: HostPayload::Round {
                round_index: world_time_ticks,
                world_time: world_time_ticks,
                report: Some(RoundReport {
                    player_verbs,
                    changed_keys: vec!["world_flag passage".to_string()],
                    ..RoundReport::default()
                }),
            },
        }
    }

    /// The observation the next turn shows the model.
    fn start_turn_and_parse_observation(state: &mut ClientState) -> serde_json::Value {
        let (_, conversation) = state.start_turn().expect("a turn is due");
        let model::Message::User { content } = &conversation[1] else {
            panic!("no observation");
        };
        serde_json::from_str(content).unwrap()
    }

    /// The world times of the rounds the next turn shows the model.
    fn start_turn_and_list_rounds(state: &mut ClientState) -> Vec<u64> {
        let observation = start_turn_and_parse_observation(state);
        let rounds = observation["recent_rounds"].as_array().expect("rounds");
        (rounds.iter())
            .map(|round| round["world_time"].as_u64().expect("a world time"))
            .collect()
    }

    #[test]
    fn a_failed_round_empties_the_queued_verbs_a_turn_shows() {
        let messages = [
            r#"{"payload":{"kind":"say","from":"player:pc","to":"session","text":"hi"}}"#,
            r#"{"payload":{"kind":"queued","intent":"q1","actor":"pc","verb":"wait"}}"#,
            r#"{"payload":{"kind":"refused","code":"STORE_IO"}}"#,
        ];
        let mut state = ClientState::default();
        for message in messages {
            state.record_message(&serde_json::from_str(message).unwrap());
        }
        let observation = start_turn_and_parse_observation(&mut state);
        assert_eq!(observation["queued_verbs"], serde_json::json!([]));
    }

    #[test]
    fn a_players_round_outlasts_later_npc_rounds_until_a_turn_shows_it() {
        let ask = || PlayerVerb {
            actor_id: "harbormouse".to_string(),
            verb_id: "ask".to_string(),
        };
        let mut state = ClientState::default();
        state.record_message(&build_round_message(1, vec![ask()]));
        for world_time_ticks in 2..20 {
            state.record_message(&build_round_message(world_time_ticks, Vec::new()));
        }
        let shown = start_turn_and_list_rounds(&mut state);
        assert_eq!(shown, [1, 13, 14, 15, 16, 17, 18, 19]);
        state.record_message(&build_round_message(20, vec![ask()]));
        let shown = start_turn_and_list_rounds(&mut state);
        assert_eq!(shown, [13, 14, 15, 16, 17, 18, 19, 20]);
    }
}
