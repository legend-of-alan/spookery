//! An open pack, and the verbs and speech its seats send it.

pub(crate) mod startup;

pub use startup::migrate_pack;

use std::collections::BTreeSet;
use std::path::{Path, PathBuf};
use std::sync::Arc;

use spookery_protocol::{CommandView, PlaceView};

use crate::diagnostic;
use crate::ecs;
use crate::entity;
use crate::game;
use crate::game::{component, Presence, Save};
use crate::intent::{self, Intent, Source, Target};
use crate::loader;
use crate::pack_defs::budget::Budget;
use crate::pack_defs::entity::ActorId;
use crate::pack_defs::rule::{Rule, TargetKind};
use crate::pack_defs::PackDefs;
use crate::rules::context::Context;
use crate::rules::effect::{self, Effect};
use crate::rules::gate;
use crate::rules::meter;
use crate::store::journal;
use crate::store::records;
use crate::store::save;
use crate::store::tape;
use crate::Reason;
use spookery_protocol::{Audience, QueuedVerb, Refusal, Speaker};

/// One say, in characters. Four kibibytes still fits in an 8 KiB client message.
const MAX_SAY_CHARS: usize = 4 * 1024;

/// An open pack: its root, its `game::Instance`, the queued intents and the pack lock `Lock`,
/// which is `()` for a session that only reads.
pub struct Session<Lock = crate::PackGuard> {
    root: PathBuf,
    instance: game::Instance,
    queue: Vec<Intent>,
    lock: Lock,
}

impl Session {
    /// Open the pack at the journal tip. `save.yaml` stays the last checkpoint.
    /// Records after that checkpoint are in the live bundle, so closed bundles stay unread.
    pub fn resume(root: &Path, lock: crate::PackGuard) -> Result<Self, Reason> {
        let Session {
            root,
            instance,
            queue,
            lock: (),
        } = startup::load_tip(root, &lock)?;
        let world = instance.world();
        tracing::info!(
            pack_rev = world.pack_rev.as_str(),
            state_rev = world.state_rev,
            round_index = world.round_index,
            world_time = world.world_time,
            "pack opened"
        );
        Ok(Session {
            root,
            instance,
            queue,
            lock,
        })
    }

    /// The pack lock this session holds, which every write to `state/` needs.
    pub(crate) fn lock(&self) -> &crate::PackGuard {
        &self.lock
    }

    /// Play the queue with `presence` seated, and commit the round.
    pub fn play(
        &mut self,
        presence: &Presence,
        now_wall: &str,
    ) -> Result<crate::round::Output, Reason> {
        crate::round::run(self, presence, now_wall, false)
    }

    /// Commit a queued round, then fast-forward while every present PC is busy.
    /// An empty queue only fast-forwards. `Err` means the queued round did not commit.
    pub fn commit_then_fast_forward(
        &mut self,
        presence: &Presence,
        wall: &str,
    ) -> Result<Vec<crate::round::Output>, Reason> {
        let mut outputs = Vec::new();
        let committed = !self.queue.is_empty();
        if committed {
            outputs.push(self.play(presence, wall)?);
        }
        let rounds_played = u32::from(committed);
        outputs.extend(crate::round::fast_forward(
            self,
            presence,
            wall,
            rounds_played,
        ));
        Ok(outputs)
    }

    /// Play the rounds an absence earns. Only an empty session plays them.
    pub fn play_idle(&mut self, now_wall: &str, downtime_hours: u64) -> Result<(), Reason> {
        crate::round::run_idle(self, now_wall, downtime_hours)
    }

    /// Append a player's speech. `presence` is who can hear it. Speech to an actor reads
    /// `opening` and `text` as one line, and its audience is the longest run of leading words
    /// that names an actor in sight, by id or name, as a verb's target is; the rest is
    /// the text. A name two of them share is `AMBIGUOUS_NAME`, and a line that names nobody is
    /// said to the session, its text the whole line.
    pub fn say_as_player(
        &self,
        presence: &Presence,
        actor_id: &ActorId,
        audience: &Audience,
        text: &str,
    ) -> Result<tape::Record, Refusal> {
        let reader = self.world().reader();
        let entity_id = entity::Id::Actor(actor_id.clone());
        if !reader.get::<component::ControlType>(&entity_id).is_pc() {
            return Err(Reason::Schema.into());
        }
        let from = Speaker::Player(actor_id.to_string());
        let Audience::Actor(opening) = audience else {
            return Ok(self.append_speech(presence, from, Some(actor_id), Some(audience), text)?);
        };
        let mut ids = gate::list_ids(self.defs(), self.world(), presence, actor_id);
        ids.retain(|named_id| reader.contains(&entity::Id::Actor(named_id.id.as_str().into())));
        let line = format!("{opening} {text}");
        let line = line.trim();
        let (mut to, mut text) = (Audience::Session, line);
        let breaks = line.match_indices(' ').map(|(at, _)| at).rev();
        for (words, rest) in breaks.map(|at| line.split_at(at)) {
            let id = gate::resolve_id(&ids, words).map_err(|detail| Refusal {
                detail: Some(detail),
                ..Reason::AmbiguousName.into()
            })?;
            if let Some(audience_id) = id {
                (to, text) = (Audience::Actor(audience_id.to_string()), rest.trim());
                break;
            }
        }
        Ok(self.append_speech(presence, from, Some(actor_id), Some(&to), text)?)
    }

    /// Append a GM's speech, spoken as `npc_id` when it is set. An `npc_id` that is not an NPC is
    /// `SCHEMA`. With no `audience`, the place `npc_id` stands in hears it.
    pub fn say_as_gm(
        &self,
        presence: &Presence,
        npc_id: Option<&ActorId>,
        audience: Option<&Audience>,
        text: &str,
    ) -> Result<tape::Record, Reason> {
        let from = match npc_id {
            None => Speaker::Gm,
            Some(id)
                if self
                    .world()
                    .reader()
                    .get::<component::ControlType>(&entity::Id::Actor(id.clone()))
                    .get()
                    == Some(component::ControlType::Npc) =>
            {
                Speaker::Npc(id.to_string())
            }
            Some(_) => return Err(Reason::Schema),
        };
        self.append_speech(presence, from, npc_id, audience, text)
    }

    /// Append one line of speech to the tape. Speech to an actor or a place must name one in
    /// the world, and a speaker's speech to a place must be where that speaker stands. With no
    /// `audience`, the speaker's place hears it.
    fn append_speech(
        &self,
        presence: &Presence,
        from: Speaker,
        speaker_id: Option<&ActorId>,
        audience: Option<&Audience>,
        text: &str,
    ) -> Result<tape::Record, Reason> {
        let text = check_speech_text(text)?.to_string();
        let reader = self.world().reader();
        let speaker_entity_id = speaker_id.cloned().map(entity::Id::Actor);
        let speaker_place_id = (speaker_entity_id.as_ref())
            .and_then(|id| reader.get::<component::Position>(id).place_id());
        let to = match audience {
            Some(Audience::Actor(actor_id))
                if !reader.contains(&entity::Id::Actor(actor_id.as_str().into())) =>
            {
                return Err(Reason::Schema);
            }
            Some(Audience::Place(place_id))
                if speaker_id.is_some()
                    && speaker_place_id.is_none_or(|id| id != place_id.as_str()) =>
            {
                return Err(Reason::Schema);
            }
            Some(Audience::Place(place_id))
                if !reader.contains(&entity::Id::Place(place_id.as_str().into())) =>
            {
                return Err(Reason::Schema);
            }
            Some(audience) => audience.clone(),
            None => Audience::Place(speaker_place_id.ok_or(Reason::Schema)?.to_string()),
        };
        let recipient_ids = list_recipient_ids(self.world(), presence, speaker_id, &to);
        let from_name = match speaker_id {
            Some(id) => self.defs().get_name(id.as_str()).ok_or(Reason::UnknownId)?,
            None => "",
        };
        let record = tape::Record {
            seq: 0,
            from,
            from_name: from_name.to_string(),
            to,
            recipient_ids,
            text,
            round_index: self.world().round_index,
            world_time: self.world().world_time,
        };
        tape::append(&self.root, record)
    }
}

impl<Lock> Session<Lock> {
    pub fn root(&self) -> &Path {
        &self.root
    }

    pub fn defs(&self) -> &Arc<PackDefs> {
        self.instance.defs()
    }

    pub fn build_pack_summary(&self) -> spookery_protocol::PackSummary {
        self.defs().build_summary(self.world())
    }

    /// Every verb the pack's rules name: the commands a player seat may send as verbs.
    pub fn list_verb_ids(&self) -> Vec<String> {
        self.defs().list_verb_ids()
    }

    /// Every PC that exists.
    pub fn list_pcs(&self) -> impl Iterator<Item = &ActorId> {
        let actors = self.world().reader().query::<&component::ControlType>();
        (actors.iter()).filter_map(|(entity_id, control_type)| match entity_id {
            entity::Id::Actor(actor_id) if control_type.is_pc() => Some(actor_id),
            _ => None,
        })
    }

    /// The PC `text` names, by id or name, ignoring case and outer spaces. `None` when no PC
    /// has that id or name, and `AMBIGUOUS_NAME` when two do.
    pub fn resolve_pc(&self, text: &str) -> Result<Option<ActorId>, Reason> {
        let pcs = self.list_pcs().map(|id| {
            let name = self.defs().get_name(id.as_str()).ok_or(Reason::UnknownId)?;
            Ok(gate::NamedId::new(id.as_str(), name.to_string()))
        });
        let pcs = pcs.collect::<Result<Vec<_>, Reason>>()?;
        let id = gate::resolve_id(&pcs, text).map_err(|_| Reason::AmbiguousName)?;
        Ok(id.map(ActorId::from))
    }

    pub fn world(&self) -> &ecs::World<Save> {
        self.instance.world()
    }

    /// Open a round on the world and pass it, with the defs and the queue, to `play`. `Ok` keeps
    /// the round and clears the queue. `Err` rolls the world back to where the round opened,
    /// clock included, and keeps the queue. Either way the round closes. Only this and `migrate`
    /// write the session's world.
    pub(crate) fn play_or_rollback<T>(
        &mut self,
        play: impl FnOnce(&PackDefs, &mut ecs::Writer<'_, Save>, &[Intent]) -> Result<T, Reason>,
    ) -> Result<T, Reason> {
        let (defs, mut world) = self.instance.split_mut();
        world.open_round(defs.budget.max_state_keys_mutated);
        let savepoint = world.build_savepoint();
        let played = play(defs, &mut world, &self.queue);
        match &played {
            Ok(_) => self.queue.clear(),
            Err(_) => world.rollback(savepoint),
        }
        world.accept();
        played
    }

    /// Migrate the world in memory as `record` says, with no round open. Nothing here writes
    /// `save.yaml`.
    pub(crate) fn migrate(&mut self, record: &records::MigrateRecord) -> Result<(), Reason> {
        let (_, mut world) = self.instance.split_mut();
        save::migration::run(&mut world, record)
    }

    /// Gate a player's line with `presence` seated, then queue it. The line is an intent
    /// from the start, so each refusal names its id. A typed name stands for the one id in
    /// sight that has it, and a name two of them share is `AMBIGUOUS_NAME`, its detail the
    /// name and those ids, as `Briar: bram, briar`. Only a save at
    /// the last round index has no next round to name, and refuses `SCHEMA` with an empty id.
    /// Returns the queued verb and the target id it names.
    pub fn queue_player_verb(
        &mut self,
        presence: &Presence,
        actor_id: &ActorId,
        verb_id: &str,
        target: Option<&str>,
    ) -> Result<(QueuedVerb, Option<String>), gate::Refusal> {
        let words = target.filter(|token| !token.is_empty());
        let ids = match words {
            Some(_) => gate::list_ids(self.defs(), self.world(), presence, actor_id),
            None => Vec::new(),
        };
        let match_id = match words {
            Some(words) => gate::resolve_id(&ids, words).map(|id| id.map(String::from)),
            None => Ok(None),
        };
        let id = match_id.clone().unwrap_or_default();
        let token = id.as_deref().or(words);
        let Ok(mut intent) = Intent::player(self.world(), actor_id, verb_id, token) else {
            return Err(gate::Refusal {
                id: String::new(),
                code: Reason::Schema,
                detail: None,
            });
        };
        if let Err(detail) = match_id {
            return Err(gate::Refusal {
                detail: Some(detail),
                ..gate::Refusal::new(&intent, Reason::AmbiguousName)
            });
        }
        if gate::is_cancel(&intent) {
            if token.is_some() || self.queue.iter().any(|queued| queued.id == intent.id) {
                return Err(gate::Refusal::new(&intent, Reason::Schema));
            }
            gate::admit_cancel(&Context::new(self.defs(), self.world(), presence, &intent))?;
        } else {
            let picked = self.pick_rule_and_target(&intent, token);
            let (rule, target) = picked.map_err(|code| gate::Refusal::new(&intent, code))?;
            intent.target = target;
            let context = Context::new(self.defs(), self.world(), presence, &intent);
            gate::admit(&context, rule, Some(&ids))?;
        }
        let queued = QueuedVerb {
            id: intent.id.clone(),
            actor_id: actor_id.to_string(),
            verb_id: verb_id.to_string(),
        };
        let target = intent.target.token().map(String::from);
        self.queue_intent(intent);
        Ok((queued, target))
    }

    /// The rule a PC's intent picks, and the target `token` names for it. An intent already
    /// queued is `SCHEMA`.
    fn pick_rule_and_target(
        &self,
        intent: &Intent,
        token: Option<&str>,
    ) -> Result<(&Rule, Target), Reason> {
        let Some(actor_id) = &intent.actor_id else {
            return Err(Reason::Schema);
        };
        let entity_id = entity::Id::Actor(actor_id.clone());
        if !(self
            .world()
            .reader()
            .get::<component::ControlType>(&entity_id))
        .is_pc()
        {
            return Err(Reason::Schema);
        }
        let (defs, verb_id) = (self.defs(), &intent.verb_id);
        let rule = gate::pick(defs, self.world(), actor_id, intent.source, verb_id, token)?;
        let target = build_target(rule, token)?;
        if self.queue.iter().any(|queued| queued.id == intent.id) {
            return Err(Reason::Schema);
        }
        Ok((rule, target))
    }

    /// Pick the GM's intent's rule, admit it with `presence` seated, then queue it. A refusal
    /// is its code.
    pub fn queue_gm_intent(
        &mut self,
        presence: &Presence,
        spec: spookery_protocol::QueueArgs,
        new_id: impl FnOnce() -> Result<String, Reason>,
    ) -> Result<QueuedVerb, Reason> {
        let actor_id: ActorId = spec
            .actor_id
            .filter(|id| !id.is_empty() && !id.contains(':'))
            .ok_or(Reason::Schema)?
            .into();
        let verb_id = spec
            .verb_id
            .filter(|m| !m.is_empty())
            .ok_or(Reason::Schema)?;
        if !(self.world().reader()).contains(&entity::Id::Actor(actor_id.clone())) {
            return Err(Reason::UnknownId);
        }
        let token = spec.target.as_deref().filter(|t| !t.is_empty());
        let (defs, world) = (self.defs(), self.world());
        let rule = gate::pick(defs, world, &actor_id, Source::Gm, &verb_id, token)?;
        let target = build_target(rule, token)?;
        let id = match spec.id {
            Some(id) if !id.is_empty() => id,
            Some(_) => return Err(Reason::Schema),
            None => new_id()?,
        };
        if self.queue.iter().any(|intent| intent.id == id) {
            return Err(Reason::Schema);
        }
        let round_index = match spec.round_index {
            Some(index) => index,
            None => self
                .world()
                .round_index
                .checked_add(1)
                .ok_or(Reason::Schema)?,
        };
        let args = intent::Args {
            message_to: spec
                .message_to
                .map(|ids| ids.into_iter().map(ActorId::from).collect()),
        };
        let intent = Intent {
            id: id.clone(),
            round_index,
            actor_id: Some(actor_id.clone()),
            source: Source::Gm,
            verb_id: verb_id.clone(),
            target,
            args,
            rationale_code: spec.rationale_code,
        };
        let context = Context::new(defs, world, presence, &intent);
        gate::admit(&context, rule, None).map_err(|refusal| refusal.code)?;
        self.queue_intent(intent);
        Ok(QueuedVerb {
            id,
            actor_id: actor_id.into(),
            verb_id,
        })
    }

    pub fn read_player_scrollback(&self, actor_id: &ActorId) -> Result<Vec<tape::Record>, Reason> {
        tape::read_recent(&self.root, actor_id.as_str())
    }

    pub fn budget(&self) -> &Budget {
        &self.defs().budget
    }

    pub fn queued_intents(&self) -> &[Intent] {
        &self.queue
    }

    pub(crate) fn queue_intent(&mut self, intent: Intent) {
        self.queue.push(intent);
    }

    pub fn perceive(
        &self,
        presence: &Presence,
        viewer_id: &str,
    ) -> Result<crate::rules::perceive::View, Reason> {
        crate::rules::perceive::build_view_by_id(self.defs(), self.world(), presence, viewer_id)
    }

    /// The `help` commands for `actor_id`: what they can do now, and what they can name.
    pub fn build_help(
        &self,
        presence: &Presence,
        actor_id: &ActorId,
    ) -> Result<Vec<CommandView>, Reason> {
        crate::rules::lines::build_help(self.defs(), self.world(), presence, actor_id)
    }

    /// The `map` for `actor_id`: each place they visited, with the exits they saw there last.
    pub fn build_map(&self, actor_id: &ActorId) -> Result<Vec<PlaceView>, Reason> {
        crate::rules::lines::build_map(self.defs(), self.world(), actor_id, |_| true)
    }

    fn read_digest(&self) -> Result<String, Reason> {
        let journal_records =
            journal::read_checked_records(&self.root).map_err(|error| error.reason)?;
        let mut effects = Vec::new();
        for record in &journal_records {
            let records::Record::Round(round) = record else {
                continue;
            };
            for effect in &round.effects {
                effects.push((round.round_index, effect));
            }
        }
        Ok(self.render_effects_and_meters(&effects))
    }

    /// One row per meter that one actor, place or story, or the world, carries:
    /// `meter <entity> <id> <value> <max>`, the entity spelled as a rule's `of` names it.
    fn render_own_meter_rows(&self) -> Vec<String> {
        let meters = self.world().reader().query::<&component::Meter>();
        let mut rows: Vec<_> = (meters.iter())
            .flat_map(|(_, meters)| meters.iter_with_id())
            .collect();
        rows.sort_by_key(|(entity_id, id, _)| (**entity_id == entity::Id::World, *id));
        (rows.into_iter())
            .filter_map(|(entity_id, id, _)| {
                let def = self.defs().get_meter_def(entity_id, id)?;
                def.entity_id.as_ref()?;
                let value = meter::read_value(self.defs(), self.world(), entity_id, id).ok()?;
                Some(format!("meter {entity_id} {id} {value} {}", def.max))
            })
            .collect()
    }

    /// Effect rows for `outputs`, which end at this world's `round_index`, then the meter rows.
    pub fn render_digest(&self, outputs: &[crate::round::Output]) -> String {
        let start = self.world().round_index + 1 - outputs.len() as u64;
        let mut effects = Vec::new();
        for (offset, output) in outputs.iter().enumerate() {
            let round_index = start + offset as u64;
            for effect in &output.effects {
                effects.push((round_index, effect));
            }
        }
        self.render_effects_and_meters(&effects)
    }

    fn render_effects_and_meters(&self, effects: &[(u64, &Effect)]) -> String {
        let mut rows = Vec::new();
        for (round_index, effect) in effects {
            rows.push(format!(
                "effect {} {round_index} {}",
                effect.kind.as_str(),
                effect::to_json(effect)
            ));
        }
        rows.extend(self.render_own_meter_rows());
        if rows.is_empty() {
            String::new()
        } else {
            rows.join("\n") + "\n"
        }
    }
}

impl Session<()> {
    /// Open the pack at the journal tip and write nothing, so the pack lock is not needed.
    /// A read guard waits out a write in progress and drops once the session is built.
    /// A crash the writer has not recovered is read as it stands.
    ///
    /// A peeked session holds no lock, so it cannot play a round:
    ///
    /// ```compile_fail
    /// # let root = std::path::Path::new("pack");
    /// let presence = spookery_engine::Presence::default();
    /// spookery_engine::Session::peek(root).unwrap().play(&presence, "");
    /// ```
    pub fn peek(root: &Path) -> Result<Session<()>, Reason> {
        let _read = crate::store::lock::take_read(root)?;
        Ok(startup::peek_tip(root)?)
    }

    /// The host text at the journal tip: effect rows from the journal, then the meter rows.
    /// One read guard covers the session and the journal read, so both come from one save.
    pub fn peek_digest(root: &Path) -> Result<String, Reason> {
        let _read = crate::store::lock::take_read(root)?;
        startup::peek_tip(root)?.read_digest()
    }

    /// Open the pack. A save that later journal records continue is a checkpoint,
    /// and resume checks the tip instead.
    pub fn open(root: &Path) -> Result<Self, Reason> {
        if !root.join("pack.yaml").is_file() {
            return Err(Reason::NotInSpec);
        }
        let save_bytes = journal::read_save(&root.join(save::FILE))?;
        let defs = Arc::new(
            loader::run(root).map_err(|diagnostics| diagnostic::find_reason(&diagnostics))?,
        );
        let save = save::load(root, Some(&defs), &save_bytes)
            .map_err(|diagnostics| diagnostic::find_reason(&diagnostics))?;
        Ok(Self {
            root: root.to_path_buf(),
            instance: game::Instance::new(save, defs),
            queue: Vec::new(),
            lock: (),
        })
    }

    /// A session on a save from memory, for replay. Nothing is checked: each journal record's
    /// hash proves the save it reaches.
    pub(crate) fn from_parts(pack: &Path, save: Save, defs: Arc<PackDefs>) -> Self {
        Self {
            root: pack.to_path_buf(),
            instance: game::Instance::new(save, defs),
            queue: Vec::new(),
            lock: (),
        }
    }
}

/// Seated players who hear this speech. A seated speaker is included.
fn list_recipient_ids(
    world: &ecs::World<Save>,
    presence: &Presence,
    speaker_id: Option<&ActorId>,
    audience: &Audience,
) -> Vec<String> {
    let mut ids = BTreeSet::new();
    let seated = &presence.actors_present;
    match audience {
        Audience::Session => {
            ids.extend(seated.iter().map(ActorId::to_string));
        }
        Audience::Place(place_id) => {
            let here = world.list_actor_ids_at(place_id);
            ids.extend(
                seated
                    .iter()
                    .filter(|id| here.contains(id))
                    .map(ActorId::to_string),
            );
        }
        Audience::Actor(actor_id) => {
            if seated.iter().any(|id| *id == *actor_id.as_str()) {
                ids.insert(actor_id.to_string());
            }
        }
    }
    if let Some(speaker_id) = speaker_id.filter(|speaker_id| seated.contains(speaker_id)) {
        ids.insert(speaker_id.to_string());
    }
    ids.into_iter().collect()
}

/// The target a typed token is for `rule`: none for a habit or a verb that takes none, else
/// the token as the kind the verb takes. A token where none fits, or none where one is
/// needed, is `SCHEMA`.
fn build_target(rule: &Rule, token: Option<&str>) -> Result<Target, Reason> {
    match (rule.kind.target_kind(), token) {
        (TargetKind::None, None) => Ok(Target::Empty),
        (TargetKind::None, Some(_)) | (_, None) => Err(Reason::Schema),
        (kind, Some(id)) => Ok(Target::new(kind, id)),
    }
}

fn check_speech_text(text: &str) -> Result<&str, Reason> {
    if text.is_empty() || text.contains('\n') || text.chars().count() > MAX_SAY_CHARS {
        return Err(Reason::Schema);
    }
    Ok(text)
}
