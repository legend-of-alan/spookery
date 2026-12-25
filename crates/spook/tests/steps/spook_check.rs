use std::collections::BTreeSet;
use std::fs;
use std::path::Path;

use cucumber::{then, when};
use serde_json::Value;
use spookery_engine::{component::Flag, entity};

use crate::support;
use crate::World;

use super::host;
use super::pack_copy::{
    add_verb, format_meter_entry, replace_in_file, write_file, write_tide_story,
};

const DIAGNOSTIC_KEYS: [&str; 7] = ["file", "line", "column", "path", "code", "message", "hint"];

#[when(expr = "the operator runs spook check")]
async fn the_operator_runs_it(world: &mut World) {
    let pack = support::build_pack_arg(host::find_pack(world));
    host::run(world, &["check", &pack]).await;
}

#[when(expr = "the operator runs spook check --json")]
async fn the_operator_runs_it_with_json(world: &mut World) {
    run_with_json(world).await;
}

#[when(expr = "the copy is broken by {string}")]
fn the_copy_is_broken_by(world: &mut World, breakage: String) {
    let pack = host::find_pack(world).to_path_buf();
    break_pack(&pack, &breakage);
    world.pack_files_before = support::read_files(&pack);
}

#[when(expr = "the operator runs spook check --json again")]
async fn the_operator_runs_it_with_json_again(world: &mut World) {
    world.first_stdout = world.stdout.clone();
    run_with_json(world).await;
}

#[when(expr = "the wheel shed's exit is removed")]
fn the_wheel_sheds_exit_is_removed(world: &mut World) {
    let pack = host::find_pack(world).to_path_buf();
    replace_in_file(
        &pack.join("world/map.yaml"),
        "  - path: gate_yard <-> wheel_shed\n",
        "  - path: wheel_shed -> gate_yard\n",
    );
}

#[when(regex = r"^travel in verbs.yaml teleports (at once|inside a nested attempt)$")]
fn travel_in_verbs_yaml_teleports(world: &mut World, walk: String) {
    let pack = host::find_pack(world).to_path_buf();
    let teleport = match walk.as_str() {
        "at once" => "      - move:\n          via: target\n          teleport: true\n",
        _ => "      - attempt: { total: 1, success_at: 1, success: [{ move: { via: target, teleport: true } }] }\n",
    };
    let move_effect = "      - move:\n          via: target\n";
    replace_in_file(&pack.join("rules/verbs.yaml"), move_effect, teleport);
}

#[when(expr = "the pack's gm_brief runs to {int} characters")]
fn the_pack_gm_brief_runs_to(world: &mut World, chars: usize) {
    host::append_gm_brief(host::find_pack(world), &"a".repeat(chars));
}

#[when(expr = "a verb's if names flag {string}, which no rule sets")]
fn a_verb_names_an_unset_flag(world: &mut World, flag: String) {
    let verb_yaml = format!(
        "\n  - id: test_{flag}\n    when:\n      verb: test_{flag}\n    if:\n      - flag: {{ of: rowan, id: {flag}, is: true }}\n    do: []\n"
    );
    add_verb(host::find_pack(world), &verb_yaml);
}

#[when(expr = "a change rule's when names flag {string}, which no rule sets")]
fn a_change_rule_names_an_unset_flag(world: &mut World, flag: String) {
    let story_yaml = format!(
        "schema: story
id: watch
rules:
  - id: on_{flag}
    when:
      change:
        flag: {flag}
        becomes: true
    do: []
"
    );
    write_file(host::find_pack(world), "story/watch.yaml", &story_yaml);
}

#[when(expr = "a story file holds the rule {string}")]
fn a_story_file_holds_the_rule(world: &mut World, rule_yaml: String) {
    let story_yaml =
        format!("schema: story\nid: watch\nrules:\n  - {{ id: watch, {rule_yaml} }}\n");
    write_file(host::find_pack(world), "story/watch.yaml", &story_yaml);
}

#[when(expr = "an exit's revealed_by names flag {string}, which no rule sets")]
fn an_exit_names_an_unset_flag(world: &mut World, flag: String) {
    let path_line = format!("  - path: loft -> mill_lane\n    revealed_by: {flag}\n");
    support::append(&host::find_pack(world).join("world/map.yaml"), &path_line);
}

#[when(expr = "rowan's cast file gives rowan the flag {string}")]
fn the_cast_file_gives_rowan_the_flag(world: &mut World, flag: String) {
    add_after(
        &host::find_pack(world).join("cast/pc-rowan.yaml"),
        "place: docks_shop\n",
        &format!("flags:\n  - {flag}\n"),
    );
}

#[when(expr = "the save gives rowan the flag {string}")]
fn the_save_gives_rowan_the_flag(world: &mut World, flag: String) {
    support::edit_save(host::find_pack(world), |now| {
        (now.get_mut::<Flag>(&entity::Id::Actor("rowan".into()))
            .set(&flag, true))
        .unwrap_or_else(|err| panic!("set {flag}: {err}"));
    });
}

#[when(expr = "the save is matched to the pack")]
fn the_save_is_matched_to_the_pack(world: &mut World) {
    support::match_save_to_pack(host::find_pack(world));
}

#[then(expr = "the report names {string}")]
fn the_report_names(world: &mut World, text: String) {
    assert!(
        world.stderr.contains(&text),
        "missing {text}\n{}",
        world.stderr
    );
}

#[then(expr = "the report has a location for {string}")]
fn the_report_has_a_location_for(world: &mut World, file: String) {
    let located = world.stderr.lines().any(|line| {
        let Some(rest) = line.strip_prefix(&file) else {
            return false;
        };
        rest.starts_with(':')
            && line.contains('(')
            && (rest.contains(": ")
                || rest[1..]
                    .chars()
                    .next()
                    .is_some_and(|ch| ch.is_ascii_digit()))
    });
    assert!(located, "no location for {file}\n{}", world.stderr);
}

#[then(expr = "stdout is a JSON array of diagnostics")]
fn stdout_is_a_json_array_of_diagnostics(world: &mut World) {
    for item in parse_json_stdout(world) {
        let object = item
            .as_object()
            .unwrap_or_else(|| panic!("not an object: {item}"));
        for key in DIAGNOSTIC_KEYS {
            assert!(object.contains_key(key), "missing {key} in {item}");
        }
        assert_eq!(object.len(), DIAGNOSTIC_KEYS.len(), "{item}");
        assert!(item["file"].is_string(), "{item}");
        assert!(item["code"].is_string(), "{item}");
        assert!(item["message"].is_string(), "{item}");
        assert!(item["line"].is_u64() || item["line"].is_null(), "{item}");
        assert!(
            item["column"].is_u64() || item["column"].is_null(),
            "{item}"
        );
        assert!(
            item["hint"].as_str().is_some_and(|hint| !hint.is_empty()),
            "{item}"
        );
    }
}

#[then(
    expr = "a JSON diagnostic has code {string} file {string} path {string} and null line and column"
)]
fn a_json_diagnostic_has_code_file_path_and_null_line(
    world: &mut World,
    code: String,
    file: String,
    path: String,
) {
    let found = parse_json_stdout(world).into_iter().any(|item| {
        item["code"].as_str() == Some(code.as_str())
            && item["file"].as_str() == Some(file.as_str())
            && item["path"].as_str() == Some(path.as_str())
            && item["line"].is_null()
            && item["column"].is_null()
    });
    assert!(
        found,
        "missing {code} in {file} at {path}\n{}",
        world.stdout
    );
}

#[then(expr = "the JSON diagnostics are ordered by file, line, and path")]
fn the_json_diagnostics_are_ordered(world: &mut World) {
    let rows = parse_json_stdout(world);
    let keys: Vec<_> = rows.iter().map(build_json_sort_key).collect();
    let mut ordered = keys.clone();
    ordered.sort();
    assert_eq!(keys, ordered, "{}", world.stdout);
    let files: BTreeSet<_> = rows
        .iter()
        .filter_map(|item| item["file"].as_str())
        .collect();
    assert!(files.len() >= 2, "expected two files, got {files:?}");
}

#[then(expr = "stdout matches the earlier JSON")]
fn stdout_matches_the_earlier_json(world: &mut World) {
    assert_eq!(world.stdout, world.first_stdout);
}

#[then(expr = "the JSON array is one diagnostic code {string} file {string} path {string}")]
fn the_json_array_is_one_diagnostic(world: &mut World, code: String, file: String, path: String) {
    let rows = parse_json_stdout(world);
    assert_eq!(rows.len(), 1, "{}", world.stdout);
    assert_eq!(
        rows[0]["code"].as_str(),
        Some(code.as_str()),
        "{}",
        world.stdout
    );
    assert_eq!(
        rows[0]["file"].as_str(),
        Some(file.as_str()),
        "{}",
        world.stdout
    );
    assert_eq!(
        rows[0]["path"].as_str(),
        Some(path.as_str()),
        "{}",
        world.stdout
    );
}

fn parse_json_stdout(world: &World) -> Vec<Value> {
    let trimmed = world.stdout.trim_end_matches(['\n', '\r']);
    assert_eq!(
        world.stdout,
        format!("{trimmed}\n"),
        "stdout should be one JSON value and a newline"
    );
    let value: Value =
        serde_json::from_str(trimmed).unwrap_or_else(|err| panic!("{err}\n{}", world.stdout));
    value
        .as_array()
        .unwrap_or_else(|| panic!("not an array\n{}", world.stdout))
        .clone()
}

fn build_json_sort_key(value: &Value) -> (String, Option<u64>, Option<String>) {
    (
        value["file"].as_str().unwrap_or("").to_string(),
        value["line"].as_u64(),
        value["path"].as_str().map(str::to_string),
    )
}

/// Puts a meter row the pack does not define in the save as its file holds it.
#[when(expr = "the save gives meters to {word}")]
fn the_save_gives_meters_to(world: &mut World, entity_text: String) {
    let row = serde_json::json!({ "vigor": { "base": 1, "offset": 0 } });
    put_save_row(world, "meters", &entity_text, row);
}

#[when(expr = "the save gives flag lit to {word}")]
fn the_save_gives_flag_lit_to(world: &mut World, entity_text: String) {
    put_save_row(world, "flags", &entity_text, serde_json::json!(["lit"]));
}

fn put_save_row(world: &World, store_id: &str, entity_text: &str, row: serde_json::Value) {
    let pack = host::find_pack(world);
    let mut save = support::read_save_json(pack);
    save[store_id][entity_text] = row;
    support::write_save(pack, &serde_json::from_value(save).unwrap());
}

/// Runs `spook check --json` on the pack.
async fn run_with_json(world: &mut World) {
    let pack = host::find_pack(world).to_path_buf();
    host::run(world, &["check", "--json", &support::build_pack_arg(&pack)]).await;
}

/// Writes `added` after `line` in the file at `file_path`.
fn add_after(file_path: &Path, line: &str, added: &str) {
    replace_in_file(file_path, line, &format!("{line}{added}"));
}

/// Adds `actor_id` to the save as a pc in the shop, whether or not the cast has them.
fn add_saved_actor(pack: &Path, actor_id: &str) {
    for (after, row) in [
        ("  aldric: npc\n", format!("  {actor_id}: pc\n")),
        (
            "  aldric: docks_shop\n",
            format!("  {actor_id}: docks_shop\n"),
        ),
    ] {
        let save_path = pack.join("state/save.yaml");
        replace_in_file(&save_path, after, &format!("{after}{row}"));
    }
}

/// The body of a verb rule that sets the world flag `tide_turned`, which makes `mark` in
/// `story/tide.yaml` a world change rule.
const TURN_TIDE: &str = "    do:\n      - flag: { of: world, id: tide_turned, value: true }\n";

/// Writes `rules/modifiers.yaml` with these entries.
fn write_modifiers(pack: &Path, entries: &str) {
    let text = format!("schema: modifiers\nmodifiers:\n{entries}");
    write_file(pack, "rules/modifiers.yaml", &text);
}

/// Writes `world/meters.yaml` with one meter, `dawn`.
fn write_world_dawn(pack: &Path) {
    let text = format!(
        "schema: meters\nmeters:\n{}",
        format_meter_entry("dawn", None)
    );
    write_file(pack, "world/meters.yaml", &text);
}

/// Appends verb rule `verb_id`, for the verb of the same id, with `body` after its `when`.
fn add_verb_rule(pack: &Path, verb_id: &str, body: &str) {
    add_verb(
        pack,
        &format!("\n  - id: {verb_id}\n    when:\n      verb: {verb_id}\n{body}"),
    );
}

/// Gives the `ending` story a `meters:` list of this one meter, `meter_id`.
fn declare_ending_meter(pack: &Path, meter_id: &str) {
    let meters = format!(
        "id: ending\nmeters:\n{}",
        format_meter_entry(meter_id, None)
    );
    replace_in_file(&pack.join("story/ending.yaml"), "id: ending\n", &meters);
}

/// Replaces the first `from` in the pack's asset manifest with `to`.
fn replace_in_manifest(pack: &Path, from: &str, to: &str) {
    replace_in_file(&pack.join("assets/manifest.yaml"), from, to);
}

/// Breaks the pack copy the way `breakage` names.
fn break_pack(pack: &Path, breakage: &str) {
    match breakage {
        "zero commit_every" | "zero checkpoint_every" => {
            support::add_pack_key(pack, breakage.trim_start_matches("zero "), 0);
        }
        "gm_notes in pack.yaml" => {
            replace_in_file(&pack.join("pack.yaml"), "id: docks-001\n", "id: docks-001\ngm_notes: grim\n");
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
            let save_path = pack.join("state/save.yaml");
            let text = fs::read_to_string(&save_path).unwrap();
            let text = text.replacen("pack_rev: blake2s:", "pack_rev: blake2s:0", 1);
            fs::write(save_path, text).unwrap();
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
        "two paths with one id" => support::append(
            &pack.join("world/map.yaml"),
            "  - path: docks_shop -> docks_street\n",
        ),
        "a dotted path id" => replace_in_file(
            &pack.join("world/map.yaml"),
            "    id: stairs\n",
            "    id: shop.stairs\n",
        ),
        "exits in a place file" => support::append(
            &pack.join("world/places/docks_shop.yaml"),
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
        "two bad meter adds in the wait rule's do" => replace_in_file(
            &pack.join("rules/verbs.yaml"),
            "      verb: wait\n    do: []\n",
            "      verb: wait\n    do:\n      - meter: { of: self, id: vigor, add: \"1 +\" }\n      - meter: { of: self, id: vigor, add: \"2 *\" }\n",
        ),
        "a verb named say" => replace_in_file(
            &pack.join("rules/verbs.yaml"),
            "      verb: wait\n",
            "      verb: say\n",
        ),
        "a cast role named kind" => replace_in_file(
            &pack.join("cast/pc-rowan.yaml"),
            "control_type: pc\n",
            "kind: pc\n",
        ),
        "an empty tags key" => replace_in_file(
            &pack.join("world/items/latch.yaml"),
            "tags: []\n",
            "tags:\n",
        ),
        "an empty modifiers key" => replace_in_file(
            &pack.join("state/save.yaml"),
            "modifiers: {}\n",
            "modifiers:\n",
        ),
        "flags under idle" => replace_in_file(
            &pack.join("cast/pc-rowan.yaml"),
            "  eligible: false\n",
            "  eligible: false\n  flags: []\n",
        ),
        "idle maybe" => support::add_time_key(pack, "idle", "maybe"),
        "empty idle" => support::add_time_key(pack, "idle", ""),
        "zero round interval" => support::add_time_key(pack, "round_every_real_seconds", "0"),
        "zero idle ticks" => support::add_time_key(pack, "idle_ticks_per_round", "0"),
        "a zero-tick cycle" => replace_in_file(
            &pack.join("world/world.yaml"),
            "  day: 1440\n",
            "  day: 0\n",
        ),
        "a cycle past its length" => replace_in_file(
            &pack.join("cast/mira.yaml"),
            "          to: 960\n",
            "          to: 1440\n",
        ),
        "an unknown cycle" => replace_in_file(
            &pack.join("cast/mira.yaml"),
            "          id: day\n",
            "          id: tide\n",
        ),
        "world as an actor" => replace_in_file(
            &pack.join("world/places/gate_yard.yaml"),
            "      - has_item:\n          subject: self\n          id: chock\n",
            "      - at:\n          subject: world\n          place: gate_yard\n",
        ),
        "target on a verb with none" => replace_in_file(
            &pack.join("rules/verbs.yaml"),
            "      verb: wait\n    do: []\n",
            "      verb: wait\n    do:\n      - meter: { of: target, id: hp, add: -1 }\n",
        ),
        "a meter on an item verb's target" => replace_in_file(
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
            &pack.join("cast/bram.yaml"),
            "  eligible: true\n",
            "  eligible: true\nrules:\n  - id: tally_shop_day\n    when: habit\n    do:\n      - meter: { of: self, id: shop_day, add: 1 }\n",
        ),
        "a cast meter that is global" => {
            let meters = format!("meters:\n{}", format_meter_entry("vigor", None));
            replace_in_file(&pack.join("cast/mira.yaml"), "meters:\n", &meters);
        }
        "a meter its actor lacks" => {
            write_world_dawn(pack);
            replace_in_file(
                &pack.join("cast/mira.yaml"),
                "rules:\n",
                "rules:\n  - id: bump_dawn\n    when: habit\n    do:\n      - meter: { of: self, id: dawn, add: 1 }\n",
            );
        }
        "self in a world change rule" => {
            add_verb_rule(pack, "turn_tide", TURN_TIDE);
            let fields = "    do:\n      - flag: { of: self, id: saw_tide, value: true }\n";
            write_tide_story(pack, fields);
        }
        "self in a world change rule's number" => {
            add_verb_rule(pack, "turn_tide", TURN_TIDE);
            let fields = "    do:\n      - meter: { of: rowan, id: vigor, add: self.vigor }\n";
            write_tide_story(pack, fields);
        }
        "an attempt in a world change rule" => {
            add_verb_rule(pack, "turn_tide", TURN_TIDE);
            write_tide_story(pack, "    attempt:\n      total: 2d6\n      success_at: 7\n");
        }
        "a show with no to" => add_verb_rule(
            pack,
            "ring",
            "    do:\n      - show: { text: The bell rings. }\n",
        ),
        "a show to a named actor on an arrival" => write_file(
            pack,
            "story/greet.yaml",
            "schema: story\nid: greet\nrules:\n  - id: show_arrival\n    when:\n      change:\n        arrive: docks_shop\n    do:\n      - show: { to: wren, text: Someone came in. }\n",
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
        "equipment in an unknown slot" => replace_in_file(
            &pack.join("world/items/latch.yaml"),
            "equipment_slot: weapon\n",
            "equipment_slot: belt\n",
        ),
        "a save with equipment in another slot" => replace_in_file(
            &pack.join("state/save.yaml"),
            "equipment: {}\n",
            "equipment:\n  rowan:\n    body: latch\n",
        ),
        "a missing asset manifest" => {
            fs::remove_file(pack.join("assets/manifest.yaml")).unwrap();
        }
        "a place with no scene" => replace_in_file(
            &pack.join("world/places/loft.yaml"),
            "scene: placeholder.glb\n",
            "",
        ),
        "an actor with no sprite sheet" => replace_in_manifest(pack, "  wren: {", "  ghost: {"),
        "assets too large together" => {
            let portrait_path = pack.join("assets/actors/rowan_portrait.png");
            let portrait = fs::File::options().write(true).open(portrait_path).unwrap();
            portrait.set_len(255 << 20).unwrap();
        }
        "a missing portrait" => {
            fs::remove_file(pack.join("assets/actors/rowan_portrait.png")).unwrap();
        }
        "a scene that is no glTF" => {
            let scene_path = pack.join("world/places/docks_shop.glb");
            let mut scene = fs::read(&scene_path).unwrap();
            scene[0] = b'x';
            fs::write(scene_path, scene).unwrap();
        }
        "a missing sprite sheet file" => {
            fs::remove_file(pack.join("assets/actors/rowan.png")).unwrap();
        }
        "a missing scene file" => {
            fs::remove_file(pack.join("world/places/docks_shop.glb")).unwrap();
        }
        "a sprite sheet path outside the pack" => {
            replace_in_manifest(pack, "actors/rowan.png", "../../rowan.png");
        }
        "a scene path outside the pack" => replace_in_file(
            &pack.join("world/places/docks_shop.yaml"),
            "scene: docks_shop.glb",
            "scene: ../../../shop.glb",
        ),
        "a scene in glTF 1.0" => {
            let scene_path = pack.join("world/places/docks_shop.glb");
            let mut scene = fs::read(&scene_path).unwrap();
            scene[4] = 1;
            fs::write(scene_path, scene).unwrap();
        }
        "a scene cut short" => {
            let scene_path = pack.join("world/places/docks_shop.glb");
            let mut scene = fs::read(&scene_path).unwrap();
            scene.pop();
            fs::write(scene_path, scene).unwrap();
        }
        "a sprite sheet that is no PNG" => write_file(pack, "assets/equipment/latch.png", "not a PNG"),
        "a sprite sheet too narrow for its frames" => {
            replace_in_manifest(pack, "idle: { frame_count: 1", "idle: { frame_count: 2");
        }
        "a sprite sheet with too few rows" => {
            replace_in_manifest(pack, "directions: 5", "directions: 8");
        }
        "a missing animation" => {
            replace_in_manifest(pack, "        ko: { frame_count: 1, fps: 1 }\n", "");
        }
        "an animation of its own" => {
            let dance = "        dance: { frame_count: 1, fps: 1 }\n        ko: {";
            replace_in_manifest(pack, "        ko: {", dance);
        }
        "an animation with no frames" => {
            replace_in_manifest(pack, "walk: { frame_count: 1", "walk: { frame_count: 0");
        }
        "a sprite sheet with 4 directions" => {
            replace_in_manifest(pack, "directions: 5", "directions: 4");
        }
        "a sprite sheet for an accessory" => replace_in_file(
            &pack.join("world/items/latch.yaml"),
            "equipment_slot: weapon\n",
            "equipment_slot: accessory\n",
        ),
        "a sprite sheet for a slotless item" => {
            replace_in_manifest(pack, "  latch:\n", "  tonic:\n");
        }
        "a sprite sheet for an unknown item" => {
            replace_in_manifest(pack, "  latch:\n", "  ghost:\n");
        }
        "a sprite sheet for an unknown actor" => replace_in_manifest(pack, "  rowan:\n", "  ghost:\n"),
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
        "an unknown place in a path's if" => add_after(
            &pack.join("world/map.yaml"),
            "  - path: docks_shop <-> docks_street\n",
            "    if:\n      - at: { subject: self, place: ghost }\n",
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
            "cast/world.yaml",
            "schema: cast\nid: world\ncontrol_type: npc\nplace: docks_shop\nname: World\nidle:\n  eligible: false\nexamine_text: Reserved.\n",
        ),
        "a cast id place:x" => write_file(
            pack,
            "cast/x.yaml",
            "schema: cast\nid: place:x\ncontrol_type: npc\nplace: docks_shop\nname: X\nexamine_text: A place's id.\n",
        ),
        "a cast id bob:" => write_file(
            pack,
            "cast/bob.yaml",
            "schema: cast\nid: \"bob:\"\ncontrol_type: npc\nplace: docks_shop\nname: Bob\nexamine_text: A colon.\n",
        ),
        "a save with no entity_ids" => {
            let save_path = pack.join("state/save.yaml");
            let text = fs::read_to_string(&save_path).unwrap();
            let (head, rest) = text.split_once("entity_ids:\n").expect("the save lists entity_ids");
            let (_, tail) = rest.split_once("control_types:\n").expect("the save has control types");
            fs::write(&save_path, format!("{head}control_types:\n{tail}")).unwrap();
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
        "an unknown start item" => add_after(&pack.join("cast/pc-rowan.yaml"), "place: docks_shop\n", "items:\n  ghost: 1\n"),
        "an items list on a path" => add_after(&pack.join("world/map.yaml"), "    id: stairs\n", "    items:\n      tonic: 1\n"),
        "an items list on a story" => add_after(&pack.join("story/ending.yaml"), "id: ending\n", "items:\n  tonic: 1\n"),
        "an items list on the world" => add_after(&pack.join("world/world.yaml"), "schema: world\n", "items:\n  tonic: 1\n"),
        "a cast place that is no place" => replace_in_file(&pack.join("cast/pc-rowan.yaml"), "place: docks_shop\n", "place: nowhere\n"),
        "a note place that is no place" => support::append(
            &pack.join("world/world.yaml"),
            "  - id: note_two\n    to: [mira]\n    place: nowhere\n    text: Again.\n",
        ),
        "a cast file with no place" => replace_in_file(&pack.join("cast/pc-rowan.yaml"), "place: docks_shop\n", ""),
        "a start item count of 0" => replace_in_file(&pack.join("world/places/wheel_shed.yaml"), "  chock: 1\n", "  chock: 0\n"),
        "a start flag busy" => add_after(&pack.join("world/world.yaml"), "schema: world\n", "flags:\n  - busy\n"),
        "a path start flag besides open" => add_after(&pack.join("world/map.yaml"), "    id: stairs\n", "    flags:\n      - sealed\n"),
        "a start flag on a path with no if" => add_after(&pack.join("world/map.yaml"), "  - path: docks_shop <-> docks_street\n", "    flags:\n      - open\n"),
        "a start flag listed twice" => replace_in_file(&pack.join("world/places/loft.yaml"), "name: Loft\n", "flags:\n  - dusty\n  - dusty\nname: Loft\n"),
        "a start base of an unknown meter" => add_after(&pack.join("cast/pc-rowan.yaml"), "place: docks_shop\n", "meter_bases:\n  ghost: 1\n"),
        "a start base of the actor's own meter" => add_after(&pack.join("cast/pc-rowan.yaml"), "place: docks_shop\n", "meter_bases:\n  assassination_debt: 1\n"),
        "a start base of a place's own meter" => add_after(&pack.join("world/places/docks_shop.yaml"), "  lamp_oil: 4\n", "meter_bases:\n  comfort: 1\n"),
        "a start base of a world meter" => {
            write_world_dawn(pack);
            add_after(&pack.join("world/world.yaml"), "schema: world\n", "meter_bases:\n  dawn: 1\n");
        }
        "a start base on a path" => add_after(&pack.join("world/map.yaml"), "  - path: docks_shop <-> docks_street\n", "    meter_bases:\n      vigor: 1\n"),
        "a start base on a story" => add_after(&pack.join("story/ending.yaml"), "id: ending\n", "meter_bases:\n  vigor: 1\n"),
        "a start base above base_cap" => add_after(&pack.join("cast/pc-rowan.yaml"), "place: docks_shop\n", "meter_bases:\n  might: 41\n"),
        "a start note to nobody" => replace_in_file(&pack.join("world/world.yaml"), "    to:\n      - mira\n", "    to: []\n"),
        "a start note to a stranger" => support::append(
            &pack.join("world/world.yaml"),
            "  - id: note_two\n    to: [mira, ghost]\n    text: Again.\n",
        ),
        "a start note listed twice" => support::append(
            &pack.join("world/world.yaml"),
            "  - id: note_closing_chore\n    to: [mira]\n    text: Again.\n",
        ),
        other => panic!("unknown breakage {other}"),
    }
}
