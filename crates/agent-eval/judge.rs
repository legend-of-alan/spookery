//! The judge: a model call, made in both orders, that picks the better of two transcripts, or
//! two sets of them, on each dimension it is asked about.

use serde::{Serialize, Serializer};
use serde_json::{json, Value};
use spookery_agent::model;
use spookery_model::http_model::HttpModel;

/// How to judge, sent as the system message of every call.
const RUBRIC: &str = include_str!("rubric.md");
/// The one tool a judge call offers and forces.
const TOOL_ID: &str = "record_verdict";

/// Every dimension the judge decides, in report order: a trial pair's three, then a set's.
pub(crate) const DIMENSIONS: [&str; 4] = ["coherence", "fun_and_immersion", "challenge", "variety"];

/// The judge's verdict on one dimension: the side both orders picked, a tie both orders
/// gave, or `Unsure` when the two orders disagree.
#[derive(Serialize)]
#[serde(rename_all = "snake_case")]
pub(crate) enum Verdict {
    A,
    B,
    Tie,
    Unsure,
}

/// What the judge decided on one pair or set: a verdict per dimension, and its `reason` from
/// each order, A first and then B first.
#[derive(Serialize)]
pub(crate) struct Decision {
    #[serde(serialize_with = "serialize_as_map")]
    pub(crate) verdicts: Vec<(&'static str, Verdict)>,
    pub(crate) reasons: [String; 2],
}

/// What one side of a judged comparison holds: one trial's transcript, or the transcripts of
/// a case's trials.
pub(crate) enum Subject<'a> {
    Pair([&'a str; 2]),
    Set([&'a [&'a str]; 2]),
}

impl Subject<'_> {
    /// The dimensions the judge decides on this subject.
    fn dimensions(&self) -> &'static [&'static str] {
        match self {
            Subject::Pair(_) => &DIMENSIONS[..3],
            Subject::Set(_) => &DIMENSIONS[3..],
        }
    }

    /// The user message with side `first` under number 1 and the other under number 2. A
    /// pair's sides are headed `Transcript`, and a set's are headed `Set`, with each of its
    /// transcripts headed `Play` and its number.
    fn render_sides(&self, first: usize) -> String {
        let second = 1 - first;
        let render_side = |number: u32, side: usize| match self {
            Subject::Pair(transcripts) => format!("Transcript {number}\n\n{}", transcripts[side]),
            Subject::Set(sets) => {
                let transcripts = (sets[side].iter().zip(1..)).map(|(transcript, trial_number)| {
                    format!("Play {trial_number}\n\n{transcript}")
                });
                format!(
                    "Set {number}\n\n{}",
                    transcripts.collect::<Vec<_>>().join("\n")
                )
            }
        };
        format!("{}\n{}", render_side(1, first), render_side(2, second))
    }
}

/// Which of the two shown one call picked for one dimension.
enum Pick {
    First,
    Second,
    Tie,
}

/// One call's answer: a pick per asked dimension, and its reason.
struct Answer {
    picks: Vec<Pick>,
    reason: String,
}

/// Judges side A of `subject` against side B in two calls, one after the other: A shown
/// first, then B shown first. `label` names the pair or set in each retry warning sent to
/// `report_warning` and in the error. An error is a failed call, a reply without a
/// `record_verdict` call, or a second invalid answer, and stops the comparison.
pub(crate) async fn decide(
    http_model: &HttpModel,
    subject: &Subject<'_>,
    label: &str,
    report_warning: &mut impl FnMut(&str),
) -> Result<Decision, String> {
    let dimensions = subject.dimensions();
    let mut call = async |first: usize| {
        call_once(
            http_model,
            dimensions,
            subject.render_sides(first),
            label,
            report_warning,
        )
        .await
        .map_err(|error| format!("{label}: {error}"))
    };
    let a_first = call(0).await?;
    let b_first = call(1).await?;
    let verdicts = (dimensions
        .iter()
        .zip(a_first.picks.iter().zip(&b_first.picks)))
    .map(|(dimension, picks)| {
        let verdict = match picks {
            (Pick::First, Pick::Second) => Verdict::A,
            (Pick::Second, Pick::First) => Verdict::B,
            (Pick::Tie, Pick::Tie) => Verdict::Tie,
            _ => Verdict::Unsure,
        };
        (*dimension, verdict)
    })
    .collect();
    Ok(Decision {
        verdicts,
        reasons: [a_first.reason, b_first.reason],
    })
}

/// One judge call on `user_text`. Arguments that are not a valid answer get one retry with
/// the error sent back as the tool result.
async fn call_once(
    http_model: &HttpModel,
    dimensions: &[&str],
    user_text: String,
    label: &str,
    report_warning: &mut impl FnMut(&str),
) -> Result<Answer, String> {
    let tools = json!([build_tool(dimensions)]);
    let mut messages = vec![
        model::Message::System {
            content: RUBRIC.to_string(),
        },
        model::Message::User { content: user_text },
    ];
    let mut is_retry = false;
    loop {
        let tool_calls = (http_model.request_with_tools(&messages, &tools, Some(TOOL_ID)))
            .await
            .map_err(|err| err.to_string())?;
        let call = (tool_calls.into_iter())
            .find(|call| call.tool_id == TOOL_ID)
            .ok_or_else(|| format!("the judge replied without a {TOOL_ID} call"))?;
        let error = match parse_answer(&call.arguments, dimensions) {
            Ok(answer) => return Ok(answer),
            Err(error) if is_retry => {
                return Err(format!("the judge's {TOOL_ID} is still invalid: {error}"))
            }
            Err(error) => error,
        };
        report_warning(&format!(
            "{label}: the judge's {TOOL_ID} is invalid, asking once more: {error}"
        ));
        is_retry = true;
        let tool_call_id = call.id.clone();
        messages.push(model::Message::Assistant {
            tool_calls: vec![call],
        });
        messages.push(model::Message::Tool {
            tool_call_id,
            content: error,
        });
    }
}

/// The `record_verdict` tool: one property per dimension, each `first`, `second` or `tie`,
/// and a `reason`, all required.
fn build_tool(dimensions: &[&str]) -> Value {
    let pick = json!({ "type": "string", "enum": ["first", "second", "tie"] });
    let mut properties: serde_json::Map<String, Value> = (dimensions.iter())
        .map(|dimension| (dimension.to_string(), pick.clone()))
        .collect();
    properties.insert("reason".to_string(), json!({ "type": "string" }));
    let required: Vec<&String> = properties.keys().collect();
    json!({
        "type": "function",
        "function": {
            "name": TOOL_ID,
            "description": "Record which transcript or set is better on each dimension, and why.",
            "parameters": {
                "type": "object",
                "properties": properties,
                "required": required,
                "additionalProperties": false
            }
        }
    })
}

/// Parses a `record_verdict` call's arguments: valid JSON with each of `dimensions` set to
/// `first`, `second` or `tie`, and a `reason` string. The error says what is wrong, for the
/// judge to fix.
fn parse_answer(arguments: &str, dimensions: &[&str]) -> Result<Answer, String> {
    let value: Value = serde_json::from_str(arguments).map_err(|err| format!("not JSON: {err}"))?;
    let picks = (dimensions.iter())
        .map(
            |dimension| match value.get(dimension).and_then(Value::as_str) {
                Some("first") => Ok(Pick::First),
                Some("second") => Ok(Pick::Second),
                Some("tie") => Ok(Pick::Tie),
                _ => Err(format!("{dimension} must be first, second or tie")),
            },
        )
        .collect::<Result<_, _>>()?;
    let reason = (value.get("reason").and_then(Value::as_str))
        .ok_or_else(|| "reason must be a string".to_string())?;
    Ok(Answer {
        picks,
        reason: reason.to_string(),
    })
}

/// Writes each dimension and its verdict as one JSON object, in order.
fn serialize_as_map<S: Serializer>(
    verdicts: &[(&'static str, Verdict)],
    serializer: S,
) -> Result<S::Ok, S::Error> {
    serializer.collect_map(
        verdicts
            .iter()
            .map(|(dimension, verdict)| (dimension, verdict)),
    )
}
