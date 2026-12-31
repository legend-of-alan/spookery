//! Lints that compile runs on one rule: a change rule with action fields, factors on a rule that is
//! not a habit, an outcome without
//! an attempt, an attempt without a success list, a misplaced target, a `let:` variable that fails, and
//! a broken partial band.

use serde_saphyr::Spanned;

use crate::diagnostic::Diagnostic;
use crate::game::pack_defs;
use crate::game::pack_defs::expr::Expr;
use crate::game::pack_defs::rule::{EffectTemplate, Factor, Rule};
use crate::loader::refusal::FileText;

/// A change rule with action fields (it sets a cost, start, end, cooldown_ticks or
/// cancellable), refused on the line of `rule_id`, the id of rule `rule_index`.
pub(in crate::loader) fn find_change_with_action_fields(
    file_text: &FileText,
    rule_index: usize,
    rule_id: &Spanned<String>,
    kind: &pack_defs::rule::Kind,
    has_action_fields: bool,
) -> Vec<Diagnostic> {
    if !matches!(kind, pack_defs::rule::Kind::Change(_)) || !has_action_fields {
        return Vec::new();
    }
    let message = format!(
        "rule '{}' has a cost, start, end, cooldown_ticks, or cancellable",
        rule_id.value
    );
    let hint = "remove them; a change is a consequence, not an action";
    vec![file_text.refuse_at_rule_id(rule_index, rule_id, message, hint)]
}

/// Factors on a rule that is not a habit, refused on the line of `rule_id`, the id of rule
/// `rule_index`.
pub(in crate::loader) fn find_factors_without_habit(
    file_text: &FileText,
    rule_index: usize,
    rule_id: &Spanned<String>,
    kind: &pack_defs::rule::Kind,
    factors: &[Factor],
) -> Option<Diagnostic> {
    if matches!(kind, pack_defs::rule::Kind::Habit) || factors.is_empty() {
        return None;
    }
    let message = format!("rule '{}' has factors but is not a habit", rule_id.value);
    let hint = "remove them; only an NPC's habits are scored";
    Some(file_text.refuse_at_rule_id(rule_index, rule_id, message, hint))
}

/// Rule `rule_index` with no `attempt` but a success, partial or miss list, refused on the line
/// of `rule_id`. The lists come as success, partial, miss.
pub(in crate::loader) fn find_outcome_without_attempt(
    file_text: &FileText,
    rule_index: usize,
    rule_id: &Spanned<String>,
    attempt: Option<&pack_defs::rule::Attempt>,
    [success, partial, miss]: [&[EffectTemplate]; 3],
) -> Vec<Diagnostic> {
    if attempt.is_some() || (success.is_empty() && partial.is_empty() && miss.is_empty()) {
        return Vec::new();
    }
    let message = format!(
        "rule '{}' lists an outcome without an attempt",
        rule_id.value
    );
    let hint = "add attempt or move those effects to do";
    vec![file_text.refuse_at_rule_id(rule_index, rule_id, message, hint)]
}

/// Rule `rule_index` with an `attempt` and a partial or miss list but no success list, refused
/// on the line of `rule_id`. The lists come as success, partial, miss.
pub(in crate::loader) fn find_attempt_without_success(
    file_text: &FileText,
    rule_index: usize,
    rule_id: &Spanned<String>,
    attempt: Option<&pack_defs::rule::Attempt>,
    [success, partial, miss]: [&[EffectTemplate]; 3],
) -> Vec<Diagnostic> {
    if attempt.is_none() || !success.is_empty() || (partial.is_empty() && miss.is_empty()) {
        return Vec::new();
    }
    let message = format!(
        "rule '{}' has an attempt without a success list",
        rule_id.value
    );
    vec![file_text.refuse_at_rule_id(rule_index, rule_id, message, "add success")]
}

/// The first key in `rule` whose `target` needs a target kind other than the rule's own,
/// refused on the line of `rule_id`.
pub(in crate::loader) fn find_misplaced_target(
    rule: &Rule,
    rule_id: &Spanned<String>,
) -> Vec<Diagnostic> {
    let target_kind = rule.kind.target_kind();
    let Some((key, needs)) = rule.collect_mentions().find_misplaced_target(target_kind) else {
        return Vec::new();
    };
    let (needs, rule_target) = (needs.as_str(), target_kind.as_str());
    let message = format!(
        "rule '{}' says target in {key}, but its target is {rule_target}",
        rule.local_id
    );
    let hint = format!("give the verb target: {needs}, or name the {needs} by its id");
    let file_text = FileText::without_text(&rule.file);
    vec![file_text.refuse_at_rule_id(rule.index, rule_id, message, &hint)]
}

/// The first `let:` variable in `rule` that fails, refused on the line of `rule_id`: an id its
/// `let:` does not hold, an id a `let:` number reads at or above the line that holds it, or
/// `high` or `low` of an id whose number is not one dice group with no keep. The `let:`
/// numbers come first in `Rule::collect_exprs`, so the one at `expr_index` reads only the ids
/// above it.
pub(in crate::loader) fn find_failing_let_variable(
    rule: &Rule,
    rule_id: &Spanned<String>,
) -> Vec<Diagnostic> {
    let file_text = FileText::without_text(&rule.file);
    let lets = rule.lets.as_slice();
    for (expr_index, expr) in rule.collect_exprs().into_iter().enumerate() {
        let readable = lets.get(..expr_index).unwrap_or(lets);
        for variable in expr.collect_variables() {
            let Expr::Let { id, keep } = variable else {
                continue;
            };
            let (message, hint) = match (readable.iter().find(|(bound, _)| bound == id), keep) {
                (Some((_, Expr::Dice { keep: None, .. })), _) | (Some(_), None) => continue,
                (Some(_), Some(_)) => (
                    format!("reads high or low of '{id}', which is not one dice group with no keep"),
                    "read high or low only of an id whose number is dice such as 2d8, with no keep such as kh1",
                ),
                (None, _) if lets.iter().any(|(bound, _)| bound == id) => (
                    format!("reads '{id}' in let: at or above the line that holds it"),
                    "a let: number reads only the ids written above it",
                ),
                (None, _) => (
                    format!("reads '{id}', which its let: does not hold"),
                    "add the id to let:, or read an id that is there",
                ),
            };
            let message = format!("rule '{}' {message}", rule.local_id);
            return vec![file_text.refuse_at_rule_id(rule.index, rule_id, message, hint)];
        }
    }
    Vec::new()
}

/// The first broken partial band in rule `rule_index`, refused on the line of `rule_id`: in
/// `own_attempt`, the rule's own attempt with its partial list, or in an attempt nested in one of
/// `effect_lists`.
pub(in crate::loader) fn find_broken_partial_band(
    file_text: &FileText,
    rule_index: usize,
    rule_id: &Spanned<String>,
    own_attempt: Option<(&pack_defs::rule::Attempt, &[EffectTemplate])>,
    effect_lists: [&[EffectTemplate]; 4],
) -> Vec<Diagnostic> {
    let mut attempts: Vec<_> = own_attempt.into_iter().collect();
    for effect in effect_lists.into_iter().flatten() {
        effect.visit(|effect| {
            if let EffectTemplate::Attempt {
                attempt, partial, ..
            } = effect
            {
                attempts.push((attempt, &partial[..]));
            }
        });
    }
    let band_message = (attempts.into_iter())
        .find_map(|(attempt, partial)| find_partial_band_message(attempt, partial));
    let Some((message, hint)) = band_message else {
        return Vec::new();
    };
    let message = format!("rule '{}' {message}", rule_id.value);
    vec![file_text.refuse_at_rule_id(rule_index, rule_id, message, hint)]
}

/// What is wrong with `attempt`'s partial band, given `partial`, the list its partial outcome
/// runs, as the words after the rule's id and the hint: a `partial_at` with no list, a list
/// with no `partial_at`, or a constant `partial_at` at or above a constant `success_at`.
fn find_partial_band_message(
    attempt: &pack_defs::rule::Attempt,
    partial: &[EffectTemplate],
) -> Option<(&'static str, &'static str)> {
    let partial_at = attempt.partial_at.as_ref();
    if partial_at.is_some() && partial.is_empty() {
        return Some((
            "sets partial_at without a partial list",
            "add a partial list or remove partial_at",
        ));
    }
    if partial_at.is_none() && !partial.is_empty() {
        return Some((
            "lists partial without partial_at",
            "set partial_at under attempt",
        ));
    }
    let constants = partial_at
        .and_then(Expr::eval_constant)
        .zip(attempt.success_at.eval_constant());
    constants
        .is_some_and(|(partial_at, success_at)| partial_at >= success_at)
        .then_some((
            "sets partial_at at or above success_at",
            "set partial_at strictly below success_at",
        ))
}
