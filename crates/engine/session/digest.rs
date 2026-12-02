//! The host's digest text: effect rows from the journal or from played rounds, then meter rows.

use crate::entity;
use crate::game::component;
use crate::round;
use crate::rules::effect::{self, Effect};
use crate::rules::meter;
use crate::store::journal;
use crate::store::records;
use crate::Reason;

use super::Session;

impl<Lock> Session<Lock> {
    pub(crate) fn read_digest(&self) -> Result<String, Reason> {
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
    pub fn render_digest(&self, outputs: &[round::Output]) -> String {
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
