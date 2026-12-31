//! An open pack: its root, world and defs, the verbs its clients queue and the journal line it has
//! not committed yet. Committing rounds, speech and the digest are in its child modules, and opening
//! one at the journal tip is in `startup`. It also writes `save.yaml`, the latest
//! checkpoint, the pack version and a migrate's line under the pack lock.

pub(crate) mod commit;
mod digest;
mod speech;

use std::num::NonZeroU64;
use std::path::{Path, PathBuf};
use std::sync::Arc;

use spookery_protocol::{AreaSummary, AreaView, CommandView, WorldView};

use crate::game;
use crate::game::ecs;
use crate::game::entity::component;
use crate::game::pack_defs::entity::{self, ActorId};
use crate::game::pack_defs::rule::{Rule, TargetKind};
use crate::game::pack_defs::PackDefs;
use crate::game::{Presence, Save};
use crate::intent::{self, Intent, Source, Target};
use crate::rules::context::Context;
use crate::rules::gate;
use crate::rules::view::{self, text};
use crate::storage;
use crate::storage::journal::divergence::Divergence;
use crate::storage::journal::line;
use crate::storage::lock_guard::PackGuard;
use crate::storage::save;
use crate::storage::tape;
use crate::storage::writer;
use crate::verification::rounds;
use crate::Reason;
use spookery_protocol::QueuedVerb;

/// An open pack: its root, its `game::Instance`, the queued intents, the journal line it has not
/// committed yet, the divergence it last gave back, and the pack lock `Lock`, which is `()` for a
/// session that only reads.
pub struct Session<Lock = PackGuard> {
    root: PathBuf,
    instance: game::Instance,
    queue: Vec<Intent>,
    pending: line::Pending,
    /// How far the world had come at the last round it committed, once empty ticks have moved its
    /// clock past that round.
    progress_before_empty_ticks: Option<game::Progress>,
    divergence: Option<Divergence>,
    /// The fewest rounds the journal keeps, trimming older whole bundles at each checkpoint.
    /// `None` keeps every round.
    trim_after: Option<NonZeroU64>,
    lock: Lock,
}

impl Session {
    /// Keep at least the last `trim_after` rounds in the journal from here on, and trim older
    /// whole bundles at each checkpoint. `None` keeps every round.
    pub fn set_trim_after(&mut self, trim_after: Option<NonZeroU64>) {
        self.trim_after = trim_after;
    }

    /// The pack lock this session holds, which every write to `state/` needs.
    pub(crate) fn lock(&self) -> &PackGuard {
        &self.lock
    }

    /// Commit the line this session has not committed yet, if it holds a round. The clock goes back
    /// to that line's last round, where the next open resumes.
    pub(crate) fn commit_pending(&mut self) -> Result<(), Reason> {
        if let Some(progress) = self.progress_before_empty_ticks.take() {
            let (_, mut world) = self.instance.split_mut();
            world.set_progress(progress);
        }
        let write_guard = storage::lock::take_write(&self.root, &self.lock)?;
        let world = self.instance.world();
        writer::commit_pending(&self.root, world, &mut self.pending, &write_guard)
    }

    /// Record a verification that has run. One that passed writes `verified_ref.json`. One that
    /// failed leaves it, keeps what it did not reproduce, and gives that back unless it equals the
    /// divergence kept before.
    pub(crate) fn record_verification(
        &mut self,
        verdict: rounds::Verdict,
    ) -> Result<Option<Divergence>, Reason> {
        if let Some(divergence) = verdict.divergence {
            if self.divergence.as_ref() == Some(&divergence) {
                return Ok(None);
            }
            self.divergence = Some(divergence.clone());
            return Ok(Some(divergence));
        }
        let write_guard = storage::lock::take_write(&self.root, &self.lock)?;
        writer::write_verified_ref(&self.root, &verdict.reached_ref, &write_guard)?;
        tracing::info!(
            round_index = verdict.reached_ref.round_index,
            state_rev = verdict.reached_ref.state_rev,
            "verified"
        );
        Ok(None)
    }
}

impl<Lock> Session<Lock> {
    pub fn root(&self) -> &Path {
        &self.root
    }

    /// The divergence a verification of this session last gave back, kept for as long as the
    /// session is open. `None` until one fails.
    pub fn divergence(&self) -> Option<&Divergence> {
        self.divergence.as_ref()
    }

    pub fn defs(&self) -> &Arc<PackDefs> {
        self.instance.defs()
    }

    pub fn build_pack_summary(&self) -> spookery_protocol::PackSummary {
        self.defs().build_summary(self.world())
    }

    /// Every verb the pack's rules name: the commands a player may send as verbs.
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

    /// Gate a player's line with `presence` in the session, then queue it. The line is an intent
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
        let world = self.world();
        let Ok(mut intent) =
            Intent::player(&world.world_id, world.round_index, actor_id, verb_id, token)
        else {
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
        let target = intent.target.target_text().map(String::from);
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

    /// Pick the rule of the GM's intent, admit it with `presence` in the session, then queue it. A
    /// hold sent alone picks no rule. A refusal is its code. An id already queued, or one a habit of
    /// the next round would take, is `SCHEMA`. A hold on a PC is `ACTOR_MISMATCH`.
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
        let token = spec.target.as_deref().filter(|t| !t.is_empty());
        let is_hold_only =
            spec.hold_ticks.is_some() && token.is_none() && spec.message_to.is_none();
        let verb_id = match spec.verb_id {
            Some(verb_id) if !verb_id.is_empty() => verb_id,
            None if is_hold_only => String::new(),
            _ => return Err(Reason::Schema),
        };
        if spec.hold_ticks > Some(spookery_protocol::MAX_HOLD_TICKS) {
            return Err(Reason::Schema);
        }
        let entity_id = entity::Id::Actor(actor_id.clone());
        let reader = self.world().reader();
        if !reader.contains(&entity_id) {
            return Err(Reason::UnknownId);
        }
        if spec.hold_ticks.is_some() && reader.get::<component::ControlType>(&entity_id).is_pc() {
            return Err(Reason::ActorMismatch);
        }
        let (defs, world) = (self.defs(), self.world());
        let (rule, target) = if verb_id.is_empty() {
            (None, Target::Empty)
        } else {
            let rule = gate::pick(defs, world, &actor_id, Source::Gm, &verb_id, token)?;
            (Some(rule), build_target(rule, token)?)
        };
        let id = match spec.id {
            Some(id) if !id.is_empty() => id,
            Some(_) => return Err(Reason::Schema),
            None => new_id()?,
        };
        let next_round_index = world.round_index.checked_add(1).ok_or(Reason::Schema)?;
        let is_habit_id = defs.cast.keys().any(|npc_id| {
            let habits = defs.rules.list_habits(npc_id);
            habits.iter().any(|rule| {
                Intent::habit(&world.world_id, next_round_index, npc_id, &rule.local_id).id == id
            })
        });
        if is_habit_id || self.queue.iter().any(|intent| intent.id == id) {
            return Err(Reason::Schema);
        }
        let round_index = spec.round_index.unwrap_or(next_round_index);
        let args = intent::Args {
            message_to: spec
                .message_to
                .map(|ids| ids.into_iter().map(ActorId::from).collect()),
            hold_ticks: spec.hold_ticks,
        };
        let intent = Intent {
            id,
            round_index,
            actor_id: Some(actor_id.clone()),
            source: Source::Gm,
            verb_id,
            target,
            args,
            rationale_code: spec.rationale_code,
        };
        if let Some(rule) = rule {
            let context = Context::new(defs, world, presence, &intent);
            gate::admit(&context, rule, None).map_err(|refusal| refusal.code)?;
        }
        let queued = QueuedVerb {
            id: intent.id.clone(),
            actor_id: actor_id.into(),
            verb_id: intent.as_queued_verb_id().to_string(),
        };
        self.queue_intent(intent);
        Ok(queued)
    }

    pub fn read_player_scrollback(&self, actor_id: &ActorId) -> Result<Vec<tape::Line>, Reason> {
        tape::read_recent(&self.root, actor_id.as_str())
    }

    pub fn queued_intents(&self) -> &[Intent] {
        &self.queue
    }

    /// Take every queued intent back out, so the verbs of a round that failed to commit can be sent
    /// again.
    pub fn take_queue(&mut self) -> Vec<Intent> {
        std::mem::take(&mut self.queue)
    }

    pub(crate) fn queue_intent(&mut self, intent: Intent) {
        self.queue.push(intent);
    }

    /// What the actor `viewer_id` sees.
    pub fn perceive(&self, presence: &Presence, viewer_id: &str) -> Result<view::View, Reason> {
        view::build_by_id(self.defs(), self.world(), presence, viewer_id)
    }

    /// The area `area_id` as it is, for the GM.
    pub fn perceive_area(&self, presence: &Presence, area_id: &str) -> Result<AreaView, Reason> {
        view::build_area(self.defs(), self.world(), presence, area_id)
    }

    /// The world's meters and every area with its exits, for the GM.
    pub fn perceive_world(&self, presence: &Presence) -> Result<WorldView, Reason> {
        view::build_world(self.defs(), self.world(), presence)
    }

    /// The `help` commands for `actor_id`: what they can do now, and what they can name.
    pub fn build_help(
        &self,
        presence: &Presence,
        actor_id: &ActorId,
    ) -> Result<Vec<CommandView>, Reason> {
        text::build_help(self.defs(), self.world(), presence, actor_id)
    }

    /// The `map` for `actor_id`: each area they visited, with the exits they saw there last.
    pub fn build_map(
        &self,
        presence: &Presence,
        actor_id: &ActorId,
    ) -> Result<Vec<AreaSummary>, Reason> {
        text::build_map(self.defs(), self.world(), presence, actor_id, |_| true)
    }
}

impl Session<()> {
    /// A session on a save from memory, for `startup`'s reads of `save.yaml` and the journal tip.
    /// Nothing is checked: each journal line's hash proves the save it reaches.
    pub(crate) fn from_parts(pack: &Path, save: Save, defs: Arc<PackDefs>) -> Result<Self, Reason> {
        Ok(Self {
            root: pack.to_path_buf(),
            pending: line::Pending::new(&save)?,
            instance: game::Instance::new(save, defs),
            queue: Vec::new(),
            progress_before_empty_ticks: None,
            divergence: None,
            trim_after: None,
            lock: (),
        })
    }

    /// This session, holding `lock`.
    pub(crate) fn with_lock(self, lock: PackGuard) -> Session {
        Session {
            root: self.root,
            instance: self.instance,
            queue: self.queue,
            pending: self.pending,
            progress_before_empty_ticks: self.progress_before_empty_ticks,
            divergence: self.divergence,
            trim_after: self.trim_after,
            lock,
        }
    }

    /// Write `save.yaml` and the checkpoint file for this session's world when the open bundle
    /// ends in its checkpoint, then close that bundle, under the pack lock `guard` holds.
    pub(crate) fn write_latest_checkpoint(&self, guard: &PackGuard) -> Result<(), Reason> {
        let write_guard = storage::lock::take_write(&self.root, guard)?;
        writer::write_latest_checkpoint(&self.root, self.world(), &write_guard)
    }

    /// Store the pack files as the version this session's world is at, unless it is stored already
    /// or the files no longer hash to it, under the pack lock `guard` holds.
    pub(crate) fn store_pack_version(&self, guard: &PackGuard) -> Result<(), Reason> {
        let write_guard = storage::lock::take_write(&self.root, guard)?;
        storage::pack_versions::store(&self.root, &self.world().pack_rev, &write_guard);
        Ok(())
    }

    /// This session's instance, for migrate to change and commit.
    pub(crate) fn into_instance(self) -> game::Instance {
        self.instance
    }
}

/// Write `bytes` as `save.yaml`, under the pack lock `guard` holds.
pub(crate) fn write_save_file(root: &Path, bytes: &[u8], guard: &PackGuard) -> Result<(), Reason> {
    let _write_guard = storage::lock::take_write(root, guard)?;
    save::file::write(root, bytes)
}

/// Commit a migrate's `change` for `world` as one change line, then put `restored_save` back in
/// `save.yaml` when there is one, under the pack lock `guard` holds.
pub(crate) fn commit_migrate(
    root: &Path,
    world: &ecs::World<Save>,
    change: line::Change,
    restored_save: Option<&[u8]>,
    guard: &PackGuard,
) -> Result<(), Reason> {
    let write_guard = storage::lock::take_write(root, guard)?;
    writer::commit_migrate(root, world, change, restored_save, &write_guard)
}

/// The target a typed token is for `rule`: none for a habit or a verb that takes none, else
/// the token as the kind the verb takes. A token where none fits, or none where one is
/// needed, is `SCHEMA`.
fn build_target(rule: &Rule, token: Option<&str>) -> Result<Target, Reason> {
    match (rule.kind.target_kind(), token) {
        (TargetKind::None, None) => Ok(Target::Empty),
        (TargetKind::None, Some(_)) | (_, None) => Err(Reason::Schema),
        (kind, Some(token)) => Target::new(kind, token),
    }
}
