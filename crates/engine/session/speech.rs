//! Speech a player or the GM sends a session, appended to the tape.

use std::collections::BTreeSet;

use spookery_protocol::{Audience, Refusal, Speaker};

use crate::game::ecs;
use crate::game::entity::component;
use crate::game::pack_defs::entity::{self, ActorId};
use crate::game::{Presence, Save};
use crate::rules::gate;
use crate::store::tape;
use crate::Reason;

use super::Session;

/// One say, in characters. Four kibibytes still fits in an 8 KiB client message.
const MAX_SAY_CHARS: usize = 4 * 1024;

impl Session {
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

/// Claimed PCs that hear this speech. A claimed speaker is included.
fn list_recipient_ids(
    world: &ecs::World<Save>,
    presence: &Presence,
    speaker_id: Option<&ActorId>,
    audience: &Audience,
) -> Vec<String> {
    let mut ids = BTreeSet::new();
    let claimed = &presence.actors_present;
    match audience {
        Audience::Session => {
            ids.extend(claimed.iter().map(ActorId::to_string));
        }
        Audience::Place(place_id) => {
            let here = world.list_actor_ids_at(place_id);
            ids.extend(
                claimed
                    .iter()
                    .filter(|id| here.contains(id))
                    .map(ActorId::to_string),
            );
        }
        Audience::Actor(actor_id) => {
            if claimed.iter().any(|id| *id == *actor_id.as_str()) {
                ids.insert(actor_id.to_string());
            }
        }
    }
    if let Some(speaker_id) = speaker_id.filter(|speaker_id| claimed.contains(speaker_id)) {
        ids.insert(speaker_id.to_string());
    }
    ids.into_iter().collect()
}

fn check_speech_text(text: &str) -> Result<&str, Reason> {
    if text.is_empty() || text.contains('\n') || text.chars().count() > MAX_SAY_CHARS {
        return Err(Reason::Schema);
    }
    Ok(text)
}
