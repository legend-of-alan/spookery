//! A path as an exit from a place it leaves, where a walker on it stands, the flag that opens it,
//! and the pack's paths by id, by place and in file order.

use crate::entity;
use crate::game::component::Position;
use crate::game::ecs;
use crate::game::pack_defs;
use crate::game::pack_defs::entity::{PathId, PlaceId};
use crate::game::pack_defs::PackDefs;
use crate::game::Save;

/// The one flag a path with an `if` carries, set once someone at either end meets the `if`.
pub(crate) const OPEN_FLAG_ID: &str = "open";

impl pack_defs::path::Def {
    /// The path walked toward `to_place_id`: from its first end, or from its second when it
    /// goes both ways. `None` when it does not lead there.
    pub(crate) fn get_exit_to(&self, to_place_id: &str) -> Option<Exit<'_>> {
        let [first, second] = &self.end_place_ids;
        let from_place_id = if second == to_place_id { first } else { second };
        self.get_exit_from(from_place_id.as_str())
            .filter(|exit| exit.to_place_id() == to_place_id)
    }

    /// This path as an exit from `from_place_id`: from its first end, or from its second when it
    /// goes both ways. `None` when it does not leave `from_place_id`.
    pub fn get_exit_from(&self, from_place_id: &str) -> Option<Exit<'_>> {
        let [first, second] = &self.end_place_ids;
        let from_place_id = if first == from_place_id {
            first
        } else if self.bidirectional && second == from_place_id {
            second
        } else {
            return None;
        };
        Some(Exit {
            path_def: self,
            from_place_id,
        })
    }

    /// The path has an `if`, so the exit can stay locked until it opens.
    pub(crate) fn is_conditional(&self) -> bool {
        !self.if_.is_empty()
    }

    /// Whether the path can have flag `flag_id`: only `open`, and only on a path with an `if`.
    pub(crate) fn can_have_flag(&self, flag_id: &str) -> bool {
        flag_id == OPEN_FLAG_ID && self.is_conditional()
    }
}

/// A path as seen from a place it leaves.
#[derive(Clone, Copy)]
pub struct Exit<'d> {
    pub path_def: &'d pack_defs::path::Def,
    pub from_place_id: &'d PlaceId,
}

impl<'d> Exit<'d> {
    /// Where it goes: the end of its path that it does not leave from.
    pub(crate) fn to_place_id(self) -> &'d PlaceId {
        let [first, second] = &self.path_def.end_place_ids;
        if first == self.from_place_id {
            second
        } else {
            first
        }
    }

    /// Whether its path and the place it goes to exist.
    pub(crate) fn exists(self, reader: ecs::Reader<'_, Save>) -> bool {
        reader.contains(&entity::Id::Path(self.path_def.id.clone()))
            && reader.contains(&entity::Id::Place(self.to_place_id().clone()))
    }

    /// Where someone walking this exit stands: on its path, heading where it leads.
    pub fn build_walker_position(self) -> Position {
        Position::Path {
            path_id: self.path_def.id.clone(),
            to_place_id: self.to_place_id().clone(),
        }
    }

    /// The name a player reads: its path's name, or else the name of the place it goes to. A
    /// loaded pack has a place at every end, so the empty name never shows.
    pub(crate) fn get_name(self, defs: &'d PackDefs) -> &'d str {
        match &self.path_def.name {
            Some(name) => name,
            None => (defs.places.get(self.to_place_id())).map_or("", |place| &place.name),
        }
    }
}

impl Position {
    /// The exit a walker stands on: their path, walked toward where they head. `None` in a
    /// place, or when the pack has no such path toward that place.
    pub(crate) fn get_walked_exit<'d>(&self, defs: &'d PackDefs) -> Option<Exit<'d>> {
        let Position::Path {
            path_id,
            to_place_id,
        } = self
        else {
            return None;
        };
        defs.paths.get(path_id)?.get_exit_to(to_place_id.as_str())
    }

    /// Path `path_id` as an exit from their place, or as the exit a walker on it walks. `None`
    /// for a walker on another path.
    pub(crate) fn get_exit<'d>(&self, defs: &'d PackDefs, path_id: &PathId) -> Option<Exit<'d>> {
        match self {
            Position::Place(from_place_id) => defs
                .paths
                .get(path_id)?
                .get_exit_from(from_place_id.as_str()),
            Position::Path {
                path_id: walked_path_id,
                ..
            } if walked_path_id == path_id => self.get_walked_exit(defs),
            Position::Path { .. } => None,
        }
    }

    /// Where they stand exists: their place, or their path walked toward where they head.
    pub(crate) fn exists(&self, defs: &PackDefs, reader: ecs::Reader<'_, Save>) -> bool {
        match self {
            Position::Place(id) => reader.contains(&entity::Id::Place(id.clone())),
            Position::Path { .. } => {
                (self.get_walked_exit(defs)).is_some_and(|exit| exit.exists(reader))
            }
        }
    }

    /// The name a player reads for where they stand: their place's, or for a walker the name of
    /// the exit they walk, which follows the way they head. `None` when the pack has neither.
    pub(crate) fn get_name(&self, defs: &PackDefs) -> Option<String> {
        match self {
            Position::Place(id) => defs.places.get(id).map(|place| place.name.clone()),
            Position::Path { .. } => {
                (self.get_walked_exit(defs)).map(|exit| exit.get_name(defs).to_string())
            }
        }
    }
}

/// The exits of `from_place_id` that exist, in the file order of their paths.
pub(crate) fn list_existing<'d, 'w>(
    defs: &'d PackDefs,
    reader: ecs::Reader<'w, Save>,
    from_place_id: &str,
) -> impl Iterator<Item = Exit<'d>> + use<'d, 'w> {
    let exits = defs.paths.list_exits(from_place_id);
    exits.filter(move |exit| exit.exists(reader))
}

impl pack_defs::path::Paths {
    pub fn get(&self, id: &PathId) -> Option<&pack_defs::path::Def> {
        (self.def_index_by_path_id.get(id)).map(|&index| &self.path_defs[index])
    }

    /// The exits of `from_place_id`, in the file order of their paths, whether or not they exist.
    pub(crate) fn list_exits(&self, from_place_id: &str) -> impl Iterator<Item = Exit<'_>> {
        let entry = self
            .exit_def_indexes_by_place_id
            .get_key_value(from_place_id);
        entry.into_iter().flat_map(|(place_id, def_indexes)| {
            (def_indexes.iter())
                .filter_map(|&index| self.path_defs[index].get_exit_from(place_id.as_str()))
        })
    }

    /// Each path, in file order.
    pub fn iter(&self) -> impl Iterator<Item = &pack_defs::path::Def> {
        self.path_defs.iter()
    }
}
