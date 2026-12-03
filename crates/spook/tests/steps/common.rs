//! Steps used by more than one cucumber program.

use spookery_engine::testing::{read_position_text, replay_world};
use std::fs;
use std::io::Write;
use std::path::Path;

use cucumber::{given, then, when};
use spookery_engine::{component, ecs, entity, Save};

use super::host;
use crate::support::{self, copy_pack};
use crate::World;

pub(crate) const EVENING: u64 = 1290;

pub(crate) use crate::support::edit_save;

/// The flags `actor` holds, in id order.
pub(crate) fn read_flags(world: &ecs::World<Save>, actor: &str) -> Vec<String> {
    let actor = entity::Id::Actor(actor.into());
    let flags = world.reader().get::<component::Flag>(&actor);
    flags.iter().map(|(flag, ())| flag.to_string()).collect()
}

/// Rowan holds brass_key, and the stair door is open, as a round that ended with him in the
/// shop would have left it.
pub(crate) fn give_key(now: &mut ecs::Writer<'_, Save>) {
    now.get_mut::<component::Item>(&entity::Id::Actor("rowan".into()))
        .shift("brass_key", 1, None)
        .unwrap();
    (now.get_mut::<component::Flag>(&entity::Id::Path("stairs".into())))
        .set("open", true)
        .unwrap();
}

/// A trapdoor from the shop to a cellar, shown only to whoever carries `found_trapdoor`.
pub(crate) fn add_trapdoor(pack: &Path) {
    crate::support::append(
        &pack.join("world/map.yaml"),
        "  - path: docks_shop -> cellar\n    id: trapdoor\n    revealed_by: found_trapdoor\n",
    );
    fs::write(
        pack.join("world/places/cellar.md"),
        "---\nschema: place\nid: cellar\nname: Cellar\n---\nUnder the shop.\n",
    )
    .unwrap();
}

pub(crate) async fn run_check_json(world: &mut World) {
    let pack = host::find_pack(world).to_path_buf();
    host::run(
        world,
        &["check", "--json", &crate::support::build_pack_arg(&pack)],
    )
    .await;
}

/// Appends `yaml`, one or more verb rules, to the pack's `rules/verbs.yaml`.
pub(crate) fn add_verb(pack: &Path, yaml: &str) {
    let path = pack.join("rules/verbs.yaml");
    let mut text = fs::read_to_string(&path).unwrap();
    if !text.ends_with('\n') {
        text.push('\n');
    }
    text.push_str(yaml);
    fs::write(path, text).unwrap();
}

pub(crate) fn replace_in_file(path: &Path, from: &str, to: &str) {
    let text = fs::read_to_string(path).unwrap();
    assert!(text.contains(from), "missing {from} in {}", path.display());
    fs::write(path, text.replacen(from, to, 1)).unwrap();
}

/// Writes `added` after `line` in the file at `path`.
pub(crate) fn add_after(path: &Path, line: &str, added: &str) {
    replace_in_file(path, line, &format!("{line}{added}"));
}

/// Adds `actor` to the save as a pc in the shop, whether or not the cast has them.
fn add_saved_actor(pack: &Path, actor: &str) {
    for (after, row) in [
        ("  aldric: npc\n", format!("  {actor}: pc\n")),
        ("  aldric: docks_shop\n", format!("  {actor}: docks_shop\n")),
    ] {
        let path = pack.join("state/save.yaml");
        replace_in_file(&path, after, &format!("{after}{row}"));
    }
}

/// Writes `text` to the pack file at `file`, making its folder when the pack has none.
pub(crate) fn write_file(pack: &Path, file: &str, text: &str) {
    let path = pack.join(file);
    fs::create_dir_all(path.parent().unwrap()).unwrap();
    fs::write(path, text).unwrap();
}

/// Writes `story/tide.yaml`: one rule, `mark`, that watches the world's tide turn, with
/// `fields` written after its `when`.
pub(crate) fn write_tide_story(pack: &Path, fields: &str) {
    let when = "when:\n      change:\n        flag: tide_turned\n        becomes: true";
    let text = format!("schema: story\nid: tide\nrules:\n  - id: mark\n    {when}\n{fields}");
    write_file(pack, "story/tide.yaml", &text);
}

/// The body of a verb rule that sets the world flag `tide_turned`, which makes `mark` in
/// `story/tide.yaml` a world change rule.
const TURN_TIDE: &str = "    do:\n      - flag: { of: world, id: tide_turned, value: true }\n";

/// Writes `rules/modifiers.yaml` with these rows.
fn write_modifiers(pack: &Path, rows: &str) {
    let text = format!("schema: modifiers\nmodifiers:\n{rows}");
    write_file(pack, "rules/modifiers.yaml", &text);
}

/// Writes `world/meters.yaml` with one meter, `dawn`.
fn write_world_dawn(pack: &Path) {
    let text = format!(
        "schema: meters\nmeters:\n{}",
        format_meter_row("dawn", None)
    );
    write_file(pack, "world/meters.yaml", &text);
}

/// A meters list row for meter `id`, from 0 to 6 at base 0, with its `hidden` key when it
/// has one.
pub(crate) fn format_meter_row(id: &str, hidden: Option<bool>) -> String {
    let hidden = hidden.map_or(String::new(), |hidden| format!("    hidden: {hidden}\n"));
    format!("  - id: {id}\n    min: 0\n    base_cap: 6\n    max: 6\n    base: 0\n{hidden}")
}

/// Appends verb rule `verb_id`, for the verb of the same id, with `body` after its `when`.
fn add_verb_rule(pack: &Path, verb_id: &str, body: &str) {
    add_verb(
        pack,
        &format!("\n  - id: {verb_id}\n    when:\n      verb: {verb_id}\n{body}"),
    );
}

/// Gives the `ending` story a `meters:` list of this one meter.
fn declare_ending_meter(pack: &Path, meter: &str) {
    let meters = format!("id: ending\nmeters:\n{}", format_meter_row(meter, None));
    replace_in_file(&pack.join("story/ending.yaml"), "id: ending\n", &meters);
}

fn break_pack(pack: &Path, breakage: &str) {
    match breakage {
        "zero commit_every" | "zero checkpoint_every" => {
            support::add_pack_key(pack, breakage.trim_start_matches("zero "), 0);
        }
        "missing when" => replace_in_file(
            &pack.join("rules/verbs.yaml"),
            "  - id: exert\n    when:\n      verb: exert\n",
            "  - id: exert\n",
        ),
        "unknown field" => replace_in_file(
            &pack.join("rules/verbs.yaml"),
            "  - id: exert\n    when:\n",
            "  - id: exert\n    audiance: player\n    when:\n",
        ),
        "duplicate verb" => replace_in_file(
            &pack.join("rules/verbs.yaml"),
            "  - id: wait\n",
            "  - id: exert\n",
        ),
        "unknown format tag" => replace_in_file(
            &pack.join("rules/verbs.yaml"),
            "schema: verbs\n",
            "schema: bogus\n",
        ),
        "missing meters" => {
            fs::remove_file(pack.join("rules/meters.yaml")).unwrap();
        }
        "meter min above base_cap" => replace_in_file(
            &pack.join("rules/meters.yaml"),
            "    min: 0
    base_cap: 100
",
            "    min: 200
    base_cap: 100
",
        ),
        "unknown meter key" => replace_in_file(
            &pack.join("rules/meters.yaml"),
            "  - id: vigor
",
            "  - id: vigor
    kind: stat
",
        ),
        "meter base_cap above max" => replace_in_file(
            &pack.join("rules/meters.yaml"),
            "    base_cap: 5
    max: 5
",
            "    base_cap: 5
    max: 4
",
        ),
        "meter base outside its range" => replace_in_file(
            &pack.join("rules/meters.yaml"),
            "    base: 3
",
            "    base: 9
",
        ),
        "pack_rev mismatch" => {
            let path = pack.join("state/save.yaml");
            let text = fs::read_to_string(&path).unwrap();
            let text = text.replacen("pack_rev: blake2s:", "pack_rev: blake2s:0", 1);
            fs::write(path, text).unwrap();
        }
        "a control type with two keys" => replace_in_file(
            &pack.join("state/save.yaml"),
            "  aldric: npc\n",
            "  aldric: { npc: null, pc: null }\n",
        ),
        "exit to an unknown place" => replace_in_file(
            &pack.join("world/map.yaml"),
            "  - path: docks_shop <-> docks_street\n",
            "  - path: docks_shop <-> nowhere\n",
        ),
        "two paths with one id" => crate::support::append(
            &pack.join("world/map.yaml"),
            "  - path: docks_shop -> docks_street\n",
        ),
        "a dotted path id" => replace_in_file(
            &pack.join("world/map.yaml"),
            "    id: stairs\n",
            "    id: shop.stairs\n",
        ),
        "exits in a place file" => crate::support::insert_before_fence(
            &pack.join("world/places/docks_shop.md"),
            "exits:\n  - to: docks_street\n    id: docks_street\n",
        ),
        "a path with no arrow" => replace_in_file(
            &pack.join("world/map.yaml"),
            "  - path: gate_yard <-> loft\n",
            "  - path: gate_yard loft\n",
        ),
        "missing map" => {
            fs::remove_file(pack.join("world/map.yaml")).unwrap();
        }
        "a target alias" => replace_in_file(
            &pack.join("rules/verbs.yaml"),
            "      target: item\n",
            "      target: item_here\n",
        ),
        "a verb named look" => replace_in_file(
            &pack.join("rules/verbs.yaml"),
            "      verb: wait\n",
            "      verb: look\n",
        ),
        "a verb named say" => replace_in_file(
            &pack.join("rules/verbs.yaml"),
            "      verb: wait\n",
            "      verb: say\n",
        ),
        "a cast role named kind" => replace_in_file(
            &pack.join("cast/pc-rowan.md"),
            "control_type: pc_template\n",
            "kind: pc_template\n",
        ),
        "an empty tags key" => replace_in_file(
            &pack.join("world/items/latch.md"),
            "tags: []\n",
            "tags:\n",
        ),
        "an empty modifiers key" => replace_in_file(
            &pack.join("state/save.yaml"),
            "modifiers: {}\n",
            "modifiers:\n",
        ),
        "flags under idle" => replace_in_file(
            &pack.join("cast/pc-rowan.md"),
            "  eligible: false\n",
            "  eligible: false\n  flags: []\n",
        ),
        "idle maybe" => replace_in_file(
            &pack.join("rules/budget.yaml"),
            "schema: budget\n",
            "schema: budget\nidle: maybe\n",
        ),
        "empty idle" => replace_in_file(
            &pack.join("rules/budget.yaml"),
            "schema: budget
",
            "schema: budget
idle:
",
        ),
        "zero round interval" => replace_in_file(
            &pack.join("rules/budget.yaml"),
            "round_every_real_seconds: 300\n",
            "round_every_real_seconds: 0\n",
        ),
        "zero idle ticks" => replace_in_file(
            &pack.join("rules/budget.yaml"),
            "idle_ticks_per_round: 60\n",
            "idle_ticks_per_round: 0\n",
        ),
        "zero idle window" => replace_in_file(
            &pack.join("rules/budget.yaml"),
            "idle_act_window_ticks: 1440\n",
            "idle_act_window_ticks: 0\n",
        ),
        "a zero-tick cycle" => replace_in_file(
            &pack.join("rules/budget.yaml"),
            "  day: 1440\n",
            "  day: 0\n",
        ),
        "a cycle past its length" => replace_in_file(
            &pack.join("cast/mira.md"),
            "          to: 960\n",
            "          to: 1440\n",
        ),
        "an unknown cycle" => replace_in_file(
            &pack.join("cast/mira.md"),
            "          id: day\n",
            "          id: tide\n",
        ),
        "world as an actor" => replace_in_file(
            &pack.join("world/places/gate_yard.md"),
            "      - has_item:\n          subject: self\n          id: chock\n",
            "      - at:\n          subject: world\n          place: gate_yard\n",
        ),
        "target on a verb with none" => replace_in_file(
            &pack.join("rules/verbs.yaml"),
            "      verb: wait\n    do: []\n",
            "      verb: wait\n    do:\n      - meter: { of: target, id: hp, add: -1 }\n",
        ),
        "owner target on an item verb" => replace_in_file(
            &pack.join("rules/verbs.yaml"),
            "      verb: drop\n      target: item\n    do:\n",
            "      verb: drop\n      target: item\n    do:\n      - meter: { of: target, id: hp, add: -1 }\n",
        ),
        "a meter on a travel verb's target" => replace_in_file(
            &pack.join("rules/verbs.yaml"),
            "          via: target
",
            "          via: target
      - meter: { of: target, id: hp, add: -1 }
",
        ),
        "a travel verb's target flag besides open" => replace_in_file(
            &pack.join("rules/verbs.yaml"),
            "          via: target
",
            "          via: target
      - flag: { of: target, id: worn, value: true }
",
        ),
        "id: target with no target" => replace_in_file(
            &pack.join("rules/verbs.yaml"),
            "      verb: wait\n    do: []\n",
            "      verb: wait\n    do:\n      - item: { of: self, id: target, add: 1 }\n",
        ),
        "a save by target with none" => replace_in_file(
            &pack.join("rules/verbs.yaml"),
            "      verb: wait\n    do: []\n",
            "      verb: wait\n    do:\n      - attempt: { by: target, total: 1d20, success_at: 12 }\n",
        ),
        "target on an exit" => replace_in_file(
            &pack.join("world/map.yaml"),
            "          of: world\n          id: passage\n",
            "          of: target\n          id: passage\n",
        ),
        "a meter on the wrong actor" => replace_in_file(
            &pack.join("cast/bram.md"),
            "  eligible: true\n",
            "  eligible: true\nrules:\n  - id: tally_shop_day\n    when: habit\n    do:\n      - meter: { of: self, id: shop_day, add: 1 }\n",
        ),
        "a cast meter that is global" => {
            let meters = format!("meters:\n{}", format_meter_row("vigor", None));
            replace_in_file(&pack.join("cast/mira.md"), "meters:\n", &meters);
        }
        "a meter its actor lacks" => {
            write_world_dawn(pack);
            replace_in_file(
                &pack.join("cast/mira.md"),
                "rules:\n",
                "rules:\n  - id: bump_dawn\n    when: habit\n    do:\n      - meter: { of: self, id: dawn, add: 1 }\n",
            );
        }
        "self in a world change rule" => {
            add_verb_rule(pack, "turn_tide", TURN_TIDE);
            let fields = "    do:\n      - flag: { of: self, id: saw_tide, value: true }\n";
            write_tide_story(pack, fields);
        }
        "an attempt in a world change rule" => {
            add_verb_rule(pack, "turn_tide", TURN_TIDE);
            write_tide_story(pack, "    attempt:\n      total: 2d6\n      success_at: 7\n");
        }
        "a narrate with no to" => add_verb_rule(
            pack,
            "ring",
            "    do:\n      - narrate: { text: The bell rings. }\n",
        ),
        "a named narrate of an arrival" => write_file(
            pack,
            "story/greet.yaml",
            "schema: story\nid: greet\nrules:\n  - id: tell\n    when:\n      change:\n        arrive: docks_shop\n    do:\n      - narrate: { to: wren, text: Someone came in. }\n",
        ),
        "max_stacks 0" => write_modifiers(
            pack,
            "  - id: fatigue\n    meter: vigor\n    max_stacks: 0\n",
        ),
        "a modifier of no meter" => write_modifiers(pack, "  - id: chill\n    meter: warmth\n"),
        "a modifier for 0 ticks" => {
            write_modifiers(pack, "  - id: numb\n    meter: vigor\n");
            add_verb_rule(
                pack,
                "numbing",
                "    do:\n      - modifier: { to: self, id: numb, add: -1, ticks: 0 }\n",
            );
        }
        "a modifier listed twice" => write_modifiers(
            pack,
            "  - id: fatigue\n    meter: vigor\n    max_stacks: 4\n  - id: fatigue\n    meter: vigor\n",
        ),
        "an undefined modifier" => add_verb_rule(
            pack,
            "scorch",
            "    do:\n      - modifier: { to: self, id: scorch, add: -1, ticks: 10 }\n",
        ),
        "a story meter the world declares" => {
            write_world_dawn(pack);
            declare_ending_meter(pack, "dawn");
        }
        "a story meter a cast declares" => declare_ending_meter(pack, "shop_day"),
        "a story meter on the wrong story" => {
            declare_ending_meter(pack, "dread");
            write_file(
                pack,
                "story/prologue.yaml",
                "schema: story\nid: prologue\nrules:\n  - id: on_oil\n    when:\n      change:\n        item: lamp_oil\n        gained: true\n    do:\n      - meter: { of: \"story:prologue\", id: dread, add: 1 }\n",
            );
        }
        "an undeclared place meter" => add_verb_rule(
            pack,
            "bump",
            "    do:\n      - meter: { of: \"place:docks_street\", id: light, add: 1 }\n",
        ),
        "a repeated story id" => {
            write_file(pack, "story/later.yaml", "schema: story\nid: ending\nrules: []\n");
        }
        "an empty story id" => {
            replace_in_file(&pack.join("story/ending.yaml"), "id: ending\n", "id: \"\"\n");
        }
        "a walker on a missing exit" => replace_in_file(
            &pack.join("state/save.yaml"),
            "  rowan: docks_shop\n",
            "  rowan: { path: docks_shop.ladder, to: mira_rooms }\n",
        ),
        "a rule with id say" => replace_in_file(
            &pack.join("rules/verbs.yaml"),
            "  - id: wait\n",
            "  - id: say\n",
        ),
        "a verb named cancel" => replace_in_file(
            &pack.join("rules/verbs.yaml"),
            "      verb: wait\n",
            "      verb: cancel\n",
        ),
        "a saved item with no definition" => replace_in_file(
            &pack.join("state/save.yaml"),
            "    tonic: 1\n",
            "    tonic: 1\n    ghost: 1\n",
        ),
        "an unknown rule item" => add_verb_rule(
            pack,
            "press",
            "    do:\n      - item: { of: self, id: ghost, add: 1 }\n",
        ),
        "an item effect on a story" => add_verb_rule(
            pack,
            "press",
            "    do:\n      - item: { of: \"story:ending\", id: tonic, add: 1 }\n",
        ),
        "an item effect on a path" => add_verb_rule(
            pack,
            "press",
            "    do:\n      - item: { of: \"path:stairs\", id: tonic, add: 1 }\n",
        ),
        "partial_at without partial" => add_verb_rule(
            pack,
            "press",
            "    attempt:\n      total: 2d6 + self.vigor\n      success_at: 10\n      partial_at: 7\n    do:\n      - flag: { of: self, id: touched, value: true }\n",
        ),
        "partial without partial_at" => add_verb_rule(
            pack,
            "press",
            "    attempt:\n      total: 2d6 + self.vigor\n      success_at: 10\n    partial:\n      - flag: { of: self, id: halfway, value: true }\n",
        ),
        "partial_at above success_at" => add_verb_rule(
            pack,
            "press",
            "    attempt:\n      total: 2d6 + self.vigor\n      success_at: 10\n      partial_at: 10\n    success:\n      - flag: { of: self, id: touched, value: true }\n    partial:\n      - flag: { of: self, id: halfway, value: true }\n",
        ),
        "a nested partial_at without partial" => add_verb_rule(
            pack,
            "press",
            "    do:\n      - attempt:\n          total: 2d6 + self.vigor\n          success_at: 10\n          partial_at: 7\n          success:\n            - flag: { of: self, id: touched, value: true }\n",
        ),
        "partial without an attempt" => add_verb_rule(
            pack,
            "press",
            "    partial:\n      - flag: { of: self, id: halfway, value: true }\n",
        ),
        "a miss without success" => add_verb_rule(
            pack,
            "press",
            "    attempt:\n      total: 2d6 + self.vigor\n      success_at: 10\n    miss:\n      - flag: { of: self, id: halfway, value: true }\n",
        ),
        "a change rule with a cooldown" => replace_in_file(
            &pack.join("story/ending.yaml"),
            "        subject: pc\n    do:\n",
            "        subject: pc\n    cooldown_ticks: 2\n    do:\n",
        ),
        "a cast id world" => write_file(
            pack,
            "cast/world.md",
            "---\nschema: cast\nid: world\ncontrol_type: npc\nplace: docks_shop\nname: World\nidle:\n  eligible: false\n---\nReserved.\n",
        ),
        "a cast id place:x" => write_file(
            pack,
            "cast/x.md",
            "---\nschema: cast\nid: place:x\ncontrol_type: npc\nplace: docks_shop\nname: X\n---\nA place's id.\n",
        ),
        "a cast id bob:" => write_file(
            pack,
            "cast/bob.md",
            "---\nschema: cast\nid: \"bob:\"\ncontrol_type: npc\nplace: docks_shop\nname: Bob\n---\nA colon.\n",
        ),
        "a save with no entity_ids" => {
            let path = pack.join("state/save.yaml");
            let text = fs::read_to_string(&path).unwrap();
            let (head, rest) = text.split_once("entity_ids:\n").expect("the save lists entity_ids");
            let (_, tail) = rest.split_once("control_types:\n").expect("the save has control types");
            fs::write(&path, format!("{head}control_types:\n{tail}")).unwrap();
        }
        "entity_ids without world" => replace_in_file(&pack.join("state/save.yaml"), "  - world\n", ""),
        "a spawned place the pack lacks" => add_after(&pack.join("state/save.yaml"), "  - wren\n", "  - place:cellar\n"),
        "a story file added before round 1" => {
            fs::write(pack.join("story/later.yaml"), "schema: story\nid: later\nrules: []\n").unwrap();
        }
        "a spawned actor with no position" => replace_in_file(&pack.join("state/save.yaml"), "  rowan: docks_shop\n", ""),
        "a spawned actor with no control type" => replace_in_file(&pack.join("state/save.yaml"), "  rowan: pc\n", ""),
        "a saved actor x:" => add_saved_actor(pack, "\"x:\""),
        "a saved actor world" => add_saved_actor(pack, "world"),
        "an unknown start item" => add_after(&pack.join("cast/pc-rowan.md"), "place: docks_shop\n", "items:\n  ghost: 1\n"),
        "an items list on a path" => add_after(&pack.join("world/map.yaml"), "    id: stairs\n", "    items:\n      tonic: 1\n"),
        "an items list on a story" => add_after(&pack.join("story/ending.yaml"), "id: ending\n", "items:\n  tonic: 1\n"),
        "an items list on the world" => add_after(&pack.join("world/world.yaml"), "schema: world\n", "items:\n  tonic: 1\n"),
        "a cast place that is no place" => replace_in_file(&pack.join("cast/pc-rowan.md"), "place: docks_shop\n", "place: nowhere\n"),
        "a note place that is no place" => crate::support::append(
            &pack.join("world/world.yaml"),
            "  - id: note_two\n    to: [mira]\n    place: nowhere\n    text: Again.\n",
        ),
        "a cast file with no place" => replace_in_file(&pack.join("cast/pc-rowan.md"), "place: docks_shop\n", ""),
        "a start item count of 0" => replace_in_file(&pack.join("world/places/wheel_shed.md"), "  chock: 1\n", "  chock: 0\n"),
        "a start flag busy" => add_after(&pack.join("world/world.yaml"), "schema: world\n", "flags:\n  - busy\n"),
        "a path start flag besides open" => add_after(&pack.join("world/map.yaml"), "    id: stairs\n", "    flags:\n      - sealed\n"),
        "a start flag on a path with no if" => add_after(&pack.join("world/map.yaml"), "  - path: docks_shop <-> docks_street\n", "    flags:\n      - open\n"),
        "a start flag listed twice" => replace_in_file(&pack.join("world/places/loft.md"), "name: Loft\n", "flags:\n  - dusty\n  - dusty\nname: Loft\n"),
        "a start base of an unknown meter" => add_after(&pack.join("cast/pc-rowan.md"), "place: docks_shop\n", "meter_bases:\n  ghost: 1\n"),
        "a start base of the actor's own meter" => add_after(&pack.join("cast/pc-rowan.md"), "place: docks_shop\n", "meter_bases:\n  assassination_debt: 1\n"),
        "a start base of a place's own meter" => add_after(&pack.join("world/places/docks_shop.md"), "  lamp_oil: 4\n", "meter_bases:\n  comfort: 1\n"),
        "a start base of a world meter" => {
            write_world_dawn(pack);
            add_after(&pack.join("world/world.yaml"), "schema: world\n", "meter_bases:\n  dawn: 1\n");
        }
        "a start base on a path" => add_after(&pack.join("world/map.yaml"), "  - path: docks_shop <-> docks_street\n", "    meter_bases:\n      vigor: 1\n"),
        "a start base on a story" => add_after(&pack.join("story/ending.yaml"), "id: ending\n", "meter_bases:\n  vigor: 1\n"),
        "a start base above base_cap" => add_after(&pack.join("cast/pc-rowan.md"), "place: docks_shop\n", "meter_bases:\n  might: 41\n"),
        "a start note to nobody" => replace_in_file(&pack.join("world/world.yaml"), "    to:\n      - mira\n", "    to: []\n"),
        "a start note to a stranger" => crate::support::append(
            &pack.join("world/world.yaml"),
            "  - id: note_two\n    to: [mira, ghost]\n    text: Again.\n",
        ),
        "a start note listed twice" => crate::support::append(
            &pack.join("world/world.yaml"),
            "  - id: note_ledger_short\n    to: [mira]\n    text: Again.\n",
        ),
        other => panic!("unknown breakage {other}"),
    }
}

/// Hosts the pack and plays as `pc` with `flags`.
pub(crate) async fn play_as_pc(world: &mut World, pc: &str, flags: &[&str]) {
    let pack = host::find_pack(world).to_path_buf();
    host::listen(world, &pack).await;
    let addr = host::read_game_addr(world);
    world.play = Some(spawn_play(&addr, pc, flags));
    let first_view = if flags.contains(&"--raw") {
        "\"kind\":\"view\""
    } else {
        "You are in"
    };
    wait_play(world, first_view).await;
}

/// Starts `spook play` on `addr` with `flags`, and types `pc` at its picker the way a player
/// does.
pub(crate) fn spawn_play(addr: &str, pc: &str, flags: &[&str]) -> support::Process {
    let mut args = vec!["play", "--addr", addr];
    args.extend_from_slice(flags);
    let mut play = support::spawn(&args);
    let stdin = play
        .stdin
        .as_mut()
        .unwrap_or_else(|| panic!("play stdin is closed"));
    writeln!(stdin, "{pc}").unwrap_or_else(|err| panic!("pick {pc}: {err}"));
    stdin.flush().unwrap_or_else(|err| panic!("flush: {err}"));
    play
}

pub(crate) async fn wait_play(world: &mut World, needle: &str) {
    wait_play_until(world, |stdout| stdout.contains(needle), needle).await;
}

/// Waits until play's stdout satisfies `ready`, and keeps it in `world.stdout`.
pub(crate) async fn wait_play_until(world: &mut World, ready: impl Fn(&str) -> bool, label: &str) {
    let play = world.play.as_mut().unwrap_or_else(|| panic!("no play"));
    world.stdout = wait_proc_until(play, ready, label).await;
}

/// Waits until `proc`'s stdout satisfies `ready`, and returns it. Panics if the
/// process exits first.
pub(crate) async fn wait_proc_until(
    proc: &mut support::Process,
    ready: impl Fn(&str) -> bool,
    label: &str,
) -> String {
    host::poll_until(label, async || {
        let stdout = support::read_text(&proc.stdout);
        if ready(&stdout) {
            return Ok(stdout);
        }
        let stderr = support::read_text(&proc.stderr);
        if let Some(status) = proc
            .child
            .try_wait()
            .unwrap_or_else(|err| panic!("try_wait: {err}"))
        {
            panic!("exited {status:?} before {label}\nstdout:\n{stdout}\nstderr:\n{stderr}");
        }
        Err(format!("stdout:\n{stdout}\nstderr:\n{stderr}"))
    })
    .await
}

pub(crate) fn capture_play_stdout(world: &mut World) -> String {
    let play = world.play.as_ref().unwrap_or_else(|| panic!("no play"));
    let text = support::read_text(&play.stdout);
    world.stdout = text.clone();
    text
}

/// Put `actor_id` on path `path_id`, walking it from `from_place_id` until tick `until_ticks`.
pub(crate) fn set_busy(
    defs: &spookery_engine::testing::PackDefs,
    now: &mut ecs::Writer<'_, Save>,
    actor_id: &str,
    until_ticks: u64,
    from_place_id: &str,
    path_id: &str,
) {
    let path_def = defs.paths.get(&path_id.into());
    let exit = path_def.and_then(|path_def| path_def.get_exit_from(from_place_id));
    let exit = exit.unwrap_or_else(|| panic!("path {path_id} does not leave {from_place_id}"));
    let actor_id = entity::Id::Actor(actor_id.into());
    now.get_mut::<component::Position>(&actor_id)
        .set(exit.build_walker_position())
        .unwrap();
    now.get_mut::<component::Act>(&actor_id)
        .set_busy(until_ticks, Some(walk_action(path_id)))
        .unwrap();
}

/// A walk along path `path_id` by the travel verb.
pub(crate) fn walk_action(path_id: &str) -> spookery_engine::testing::PendingAction {
    spookery_engine::testing::PendingAction {
        verb: "travel".to_string(),
        source: spookery_engine::Source::Player,
        target: spookery_engine::Target::Path(path_id.into()),
        rule: "verb:travel".to_string(),
    }
}

#[given(expr = "a docks table")]
pub(crate) fn a_docks_table(world: &mut World) {
    let pack = crate::support::copy_pack("docks", "status");
    world.before = host::read_files(&pack);
    world.pack = Some(pack);
}

#[then(expr = "the pack bytes are unchanged")]
fn the_pack_bytes_are_unchanged(world: &mut World) {
    let pack = world
        .pack
        .as_ref()
        .unwrap_or_else(|| panic!("no docks table"));
    assert_eq!(
        host::read_files(pack),
        world.before,
        "the command wrote the pack"
    );
}

#[given(expr = "a docks table with a seated GM")]
async fn a_docks_table_with_a_seated_gm(world: &mut World) {
    let pack = copy_pack("docks", "gm-seat");
    let opened = fs::read(pack.join("state/save.yaml"))
        .unwrap_or_else(|err| panic!("read save.yaml: {err}"));
    host::listen(world, &pack).await;
    host::seat_gm(world).await;
    host::find_live_mut(world).opened_save = opened;
    world.pack = Some(pack);
}

#[given(expr = "a docks table with a seated player")]
async fn a_docks_table_with_a_seated_player(world: &mut World) {
    let pack = copy_pack("docks", "speech");
    host::listen(world, &pack).await;
    host::seat_rowan(world, &pack).await;
    world.pack = Some(pack);
}

#[when(expr = "the operator runs spook check")]
async fn the_operator_runs_spook_check(world: &mut World) {
    let pack = crate::support::build_pack_arg(host::find_pack(world));
    host::run(world, &["check", &pack]).await;
}

#[when(expr = "the operator runs spook check --json")]
async fn the_operator_runs_spook_check_json(world: &mut World) {
    run_check_json(world).await;
}

#[when(expr = "the copy is broken by {string}")]
fn the_copy_is_broken_by(world: &mut World, breakage: String) {
    let pack = host::find_pack(world).to_path_buf();
    break_pack(&pack, &breakage);
    world.before = host::read_files(&pack);
}

#[then(expr = "the check exits {int}")]
fn the_check_exits(world: &mut World, code: i32) {
    assert_eq!(world.code, Some(code), "{}\n{}", world.stdout, world.stderr);
}

#[then(expr = "round index is {int}")]
fn round_index_is(world: &mut World, index: u64) {
    assert_eq!(replay_world(host::find_pack(world)).round_index, index);
}

#[then(expr = "stdout says {string}")]
fn stdout_says(world: &mut World, text: String) {
    assert_eq!(world.stdout.trim(), text, "{}", world.stdout);
}

#[then(expr = "a line of stdout says {string}")]
fn a_line_of_stdout_says(world: &mut World, line: String) {
    let printed = world.stdout.lines().any(|printed| printed == line);
    assert!(printed, "{}", world.stdout);
}

#[then(expr = "the report says {string}")]
fn the_report_says(world: &mut World, text: String) {
    assert!(
        world.stderr.contains(&text),
        "missing {text}\n{}",
        world.stderr
    );
}

#[when(expr = "play joins the table on a free loopback address")]
async fn play_joins_the_table_on_a_free_loopback_address(world: &mut World) {
    play_as_pc(world, "rowan", &[]).await;
}

#[when(expr = "play joins the table as {string}")]
async fn play_joins_the_table_as(world: &mut World, pick: String) {
    play_as_pc(world, &pick, &[]).await;
}

#[when(expr = "play types {string}")]
fn play_types(world: &mut World, line: String) {
    write_play(world, &line);
}

pub(crate) fn write_play(world: &mut World, line: &str) {
    let play = world.play.as_mut().unwrap_or_else(|| panic!("no play"));
    let stdin = play
        .stdin
        .as_mut()
        .unwrap_or_else(|| panic!("play stdin is closed"));
    writeln!(stdin, "{line}").unwrap_or_else(|err| panic!("type: {err}"));
    stdin.flush().unwrap_or_else(|err| panic!("flush: {err}"));
}

#[then(expr = "play shows {string}")]
async fn play_shows(world: &mut World, text: String) {
    wait_play(world, &text).await;
}

#[then(expr = "play shows no protocol JSON")]
fn play_shows_no_protocol_json(world: &mut World) {
    let stdout = capture_play_stdout(world);
    assert!(!stdout.contains('{'), "{stdout}");
    assert!(!stdout.contains("\"kind\""), "{stdout}");
}

#[then(expr = "the command exits {int}")]
fn the_command_exits(world: &mut World, code: i32) {
    assert_eq!(
        world.code,
        Some(code),
        "stdout:\n{}\nstderr:\n{}",
        world.stdout,
        world.stderr
    );
}

#[then(expr = "stderr is empty")]
fn stderr_is_empty(world: &mut World) {
    assert!(world.stderr.is_empty(), "{}", world.stderr);
}

#[then(regex = r"^stderr is ([A-Z_]+)$")]
fn stderr_is(world: &mut World, code: String) {
    assert_eq!(world.stderr.trim(), code, "{}", world.stdout);
}

#[then(expr = "stdout is empty")]
fn stdout_is_empty(world: &mut World) {
    assert!(world.stdout.is_empty(), "{}", world.stdout);
}

#[then(expr = "world_time is 1080")]
fn world_time_is_1080(world: &mut World) {
    assert_eq!(replay_world(host::find_pack(world)).world_time, 1080);
}

#[then(expr = "world_time is 1085")]
async fn world_time_is_1085(world: &mut World) {
    host::wait_round(world, 1085).await;
}

/// The id of the cast member or place in `defs` whose name is `text`; any other text, such as
/// an id or an exit address, as written.
pub(crate) fn resolve_id(defs: &spookery_engine::testing::PackDefs, text: &str) -> String {
    let cast = defs.cast.keys().map(spookery_engine::ActorId::as_str);
    let mut ids = cast.chain(defs.places.keys().map(spookery_engine::PlaceId::as_str));
    let named = ids.find(|id| defs.get_name(id) == Some(text));
    named.unwrap_or(text).to_string()
}

#[given(regex = r#"^(?P<actor>\S+) is (?:in|at) (?P<place>\S+|"[^"]+")$"#)]
#[then(regex = r#"^(?P<actor>\S+) is (?:in|at) (?P<place>\S+|"[^"]+")$"#)]
fn is_in(world: &mut World, actor: String, place: String) {
    let pack = host::find_pack(world);
    let (defs, now) = (support::load_defs(pack), replay_world(pack));
    let [actor_id, place_id] =
        [&actor, &place].map(|text| resolve_id(&defs, text.trim_matches('"')));
    assert_eq!(read_position_text(&now, &actor_id), place_id);
}

#[then(regex = r"^(?P<actor>\S+) (?P<has>has|does not have) flag (?P<flag>\S+)$")]
fn has_flag(world: &mut World, actor: String, has: String, flag: String) {
    let pack = host::find_pack(world);
    let (defs, now) = (support::load_defs(pack), replay_world(pack));
    let actor_id = resolve_id(&defs, &actor);
    let flags = read_flags(&now, &actor_id);
    assert_eq!(flags.contains(&flag), has == "has", "{actor_id}: {flags:?}");
}

#[when(regex = r"^the player marks (?P<actor>\S+)$")]
async fn the_player_marks(world: &mut World, actor: String) {
    let defs = support::load_defs(host::find_pack(world));
    let line = format!("mark {}", resolve_id(&defs, &actor));
    let (mark, added) = host::send_player_line(world, &line, "\"kind\":").await;
    world.mark = mark;
    world.player_added = added;
}

#[when(expr = "the player waits")]
async fn the_player_waits(world: &mut World) {
    let (mark, added) = host::send_player_line(world, "wait", "\"kind\":").await;
    world.mark = mark;
    world.player_added = added;
}

/// The player's line was refused with `refusal`: its code, or `CODE: detail` for a refusal
/// that carries a detail.
#[then(expr = "the player is refused with {string}")]
fn the_player_is_refused_with(world: &mut World, refusal: String) {
    let wire = match refusal.split_once(": ") {
        Some((code, detail)) => format!("\"code\":\"{code}\",\"detail\":\"{detail}\""),
        None => format!("\"code\":\"{refusal}\""),
    };
    assert!(world.player_added.contains(&wire), "{}", world.player_added);
}

#[when(expr = "the player travels to {string}")]
async fn the_player_travels_to(world: &mut World, place: String) {
    let (mark, added) =
        host::send_player_line(world, &format!("travel {place}"), "\"kind\":").await;
    world.mark = mark;
    world.player_added = added;
}

#[when(expr = "the GM commits the round")]
async fn the_gm_commits_the_round(world: &mut World) {
    world.stdout = host::send_gm_tool_call(world, 2, "commit", r#"{"include_round":true}"#).await;
}

#[then(expr = "one round was played")]
fn one_round_was_played(world: &mut World) {
    assert_eq!(replay_world(host::find_pack(world)).round_index, 1);
}

#[then(expr = "no round was played")]
fn no_round_was_played(world: &mut World) {
    assert_eq!(replay_world(host::find_pack(world)).round_index, 0);
}

#[then(expr = "save.yaml is unchanged since the seat")]
fn save_is_unchanged_since_the_seat(world: &mut World) {
    let seated = host::find_live_mut(world).seated_save.clone();
    let now = fs::read(host::find_pack(world).join("state/save.yaml"))
        .unwrap_or_else(|err| panic!("read save.yaml: {err}"));
    assert_eq!(now, seated);
}

#[then(expr = "spook verify passes")]
async fn spook_verify_passes(world: &mut World) {
    let pack = host::find_pack(world).to_path_buf();
    host::run(world, &["verify", pack.to_str().unwrap()]).await;
    assert_eq!(
        world.code,
        Some(0),
        "stdout:\n{}\nstderr:\n{}",
        world.stdout,
        world.stderr
    );
}

#[when(expr = "the operator runs verify")]
async fn the_operator_runs_verify(world: &mut World) {
    let pack = host::find_pack(world).to_path_buf();
    host::run(world, &["verify", pack.to_str().unwrap()]).await;
}

#[given(expr = "the trapdoor is hidden and rowan does not carry found_trapdoor")]
async fn the_trapdoor_is_hidden(world: &mut World) {
    let pack = copy_pack("docks", "trapdoor");
    add_trapdoor(&pack);
    edit_save(&pack, |_| {});
    host::listen(world, &pack).await;
    host::seat_rowan(world, &pack).await;
    world.pack = Some(pack);
    world.player_added = host::read_player_text(world);
}

/// `help` lists the exits of this same view, so it hides what the view hides.
#[then(expr = "rowan's view does not list the trapdoor")]
fn the_view_hides_the_trapdoor(world: &mut World) {
    let view = host::read_player_text(world);
    assert!(!view.contains("trapdoor"), "the view listed it\n{view}");
    assert!(view.contains("stairs"), "the view hid the stairs\n{view}");
}

#[given(expr = "the stairs exit costs 10 ticks")]
async fn the_stairs_cost_ten_ticks(world: &mut World) {
    let pack = copy_pack("docks", "ten-ticks");
    replace_in_file(
        &pack.join("world/map.yaml"),
        "      ticks: 2\n",
        "      ticks: 10\n",
    );
    edit_save(&pack, |now| {
        give_key(now);
        now.set_world_time(EVENING);
    });
    host::listen(world, &pack).await;
    host::seat_rowan(world, &pack).await;
    world.pack = Some(pack);
}

#[when(expr = "rowan travels via stairs at tick {int}")]
async fn rowan_travels_via_stairs(world: &mut World, tick: u64) {
    assert_eq!(replay_world(host::find_pack(world)).world_time, tick);
    let (mark, added) = host::send_player_line(world, "travel stairs", "\"kind\":").await;
    world.mark = mark;
    world.player_added = added;
}

#[when(expr = "what round {int} showed is changed in its line")]
fn what_round_n_showed_is_changed(world: &mut World, round_index: u64) {
    spookery_engine::testing::journal::change_what_round_showed(
        host::find_pack(world),
        round_index,
    );
}
