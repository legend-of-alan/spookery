use std::collections::BTreeSet;
use std::fs;
use std::path::Path;

use cucumber::{then, when};
use serde_json::Value;
use spookery_engine::{component::Flag, entity};

use crate::support;
use crate::World;

use super::host;

const DIAGNOSTIC_KEYS: [&str; 7] = ["file", "line", "column", "path", "code", "message", "hint"];

#[when(expr = "the operator runs spook check --json again")]
async fn the_operator_runs_spook_check_json_again(world: &mut World) {
    world.scratch = world.stdout.clone();
    super::common::run_check_json(world).await;
}

#[when(expr = "the wheel shed's exit is removed")]
fn the_wheel_sheds_exit_is_removed(world: &mut World) {
    let pack = host::find_pack(world).to_path_buf();
    super::common::replace_in_file(
        &pack.join("world/map.yaml"),
        "  - path: gate_yard <-> wheel_shed\n",
        "  - path: wheel_shed -> gate_yard\n",
    );
}

#[when(regex = r"^travel in verbs.yaml teleports (at once|inside a nested attempt)$")]
fn travel_in_verbs_yaml_teleports(world: &mut World, walk: String) {
    let pack = host::find_pack(world).to_path_buf();
    let teleport = match walk.as_str() {
        "at once" => "      - location:\n          via: target\n          teleport: true\n",
        _ => "      - attempt: { total: 1, success_at: 1, success: [{ location: { via: target, teleport: true } }] }\n",
    };
    let location = "      - location:\n          via: target\n";
    super::common::replace_in_file(&pack.join("rules/verbs.yaml"), location, teleport);
}

#[when(expr = "the pack's gm_notes run to {int} characters")]
fn the_pack_gm_notes_run_to(world: &mut World, chars: usize) {
    host::append_gm_notes(host::find_pack(world), &"a".repeat(chars));
}

#[when(expr = "a verb's if names flag {string}, which no rule sets")]
fn a_verb_names_an_unset_flag(world: &mut World, flag: String) {
    let verb_yaml = format!(
        "\n  - id: test_{flag}\n    when:\n      verb: test_{flag}\n    if:\n      - flag: {{ of: rowan, id: {flag}, is: true }}\n    do: []\n"
    );
    super::common::add_verb(host::find_pack(world), &verb_yaml);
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
    super::common::write_file(host::find_pack(world), "story/watch.yaml", &story_yaml);
}

#[when(expr = "an exit's revealed_by names flag {string}, which no rule sets")]
fn an_exit_names_an_unset_flag(world: &mut World, flag: String) {
    let path_line = format!("  - path: loft -> mill_lane\n    revealed_by: {flag}\n");
    crate::support::append(&host::find_pack(world).join("world/map.yaml"), &path_line);
}

#[when(expr = "rowan's cast file gives rowan the flag {string}")]
fn the_cast_file_gives_rowan_the_flag(world: &mut World, flag: String) {
    super::common::add_after(
        &host::find_pack(world).join("cast/pc-rowan.md"),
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

#[then(
    expr = "a JSON diagnostic has code {string} file {string} path {string} at line {int} column {int}"
)]
fn a_json_diagnostic_has_code_file_path_at_line(
    world: &mut World,
    code: String,
    file: String,
    path: String,
    line: u64,
    column: u64,
) {
    let found = parse_json_stdout(world).into_iter().any(|item| {
        item["code"].as_str() == Some(code.as_str())
            && item["file"].as_str() == Some(file.as_str())
            && item["path"].as_str() == Some(path.as_str())
            && item["line"].as_u64() == Some(line)
            && item["column"].as_u64() == Some(column)
    });
    assert!(
        found,
        "missing {code} in {file} at {path} line {line} column {column}\n{}",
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
    assert_eq!(world.stdout, world.scratch);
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

#[when(expr = "the worked example row is appended to the verbs file")]
fn the_worked_example_row_is_appended(world: &mut World) {
    let pack = host::find_pack(world).to_path_buf();
    let path = pack.join("rules/verbs.yaml");
    let mut text = fs::read_to_string(&path).unwrap();
    if !text.ends_with('\n') {
        text.push('\n');
    }
    text.push_str(&build_worked_example_row());
    fs::write(path, text).unwrap();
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

/// The fenced row in the author-pack skill. Appending that text means a
/// broken example fails this scenario.
fn build_worked_example_row() -> String {
    let path =
        Path::new(env!("CARGO_MANIFEST_DIR")).join("../../.grok/skills/author-pack/SKILL.md");
    let text = fs::read_to_string(&path).unwrap_or_else(|err| panic!("read skill: {err}"));
    let marker = "```yaml\n";
    let start = text
        .find(marker)
        .unwrap_or_else(|| panic!("the skill has no yaml example"));
    let rest = &text[start + marker.len()..];
    let end = rest
        .find("\n```")
        .unwrap_or_else(|| panic!("the skill yaml example is not closed"));
    let body = rest[..end].replace('\r', "");
    assert!(
        body.contains("- id: scan_the_street") && body.contains("when:"),
        "the worked example is not a player verb:\n{body}"
    );
    let mut row = body;
    if !row.ends_with('\n') {
        row.push('\n');
    }
    row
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
