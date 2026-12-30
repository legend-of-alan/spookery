//! The judge: a model call, made in both orders, that picks the better of two transcripts, or
//! two sets of them, on each dimension it is asked about.

use std::fmt;

use serde::{Serialize, Serializer};
use serde_json::{json, Value};
use spookery_agent::{model, tool};
use spookery_model::http_model::HttpModel;

/// How to judge, sent as the system message of every call.
const PROMPT: &str = include_str!("judge_prompt.md");
/// The one tool a judge call offers and forces.
const TOOL_ID: &str = "record_verdict";

/// What the judge decides on. The order is the report's: a trial pair's three, then a set's.
#[derive(Clone, Copy)]
pub(crate) enum Dimension {
    Coherence,
    FunAndImmersion,
    Challenge,
    Variety,
}

/// The dimensions of a trial pair.
const PAIR_DIMENSIONS: [Dimension; 3] = [
    Dimension::Coherence,
    Dimension::FunAndImmersion,
    Dimension::Challenge,
];
/// The dimensions of a case's two sets of trials.
const SET_DIMENSIONS: [Dimension; 1] = [Dimension::Variety];

impl Dimension {
    /// Every dimension, in report order.
    pub(crate) const ALL: [Dimension; 4] = [
        Dimension::Coherence,
        Dimension::FunAndImmersion,
        Dimension::Challenge,
        Dimension::Variety,
    ];

    /// The word the `record_verdict` tool, `comparison.json` and the table use.
    fn as_str(self) -> &'static str {
        match self {
            Dimension::Coherence => "coherence",
            Dimension::FunAndImmersion => "fun_and_immersion",
            Dimension::Challenge => "challenge",
            Dimension::Variety => "variety",
        }
    }
}

impl fmt::Display for Dimension {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter.write_str(self.as_str())
    }
}

impl Serialize for Dimension {
    fn serialize<S: Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        serializer.serialize_str(self.as_str())
    }
}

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
    pub(crate) verdicts: Vec<(Dimension, Verdict)>,
    pub(crate) reasons: [String; 2],
}

/// What the judge compares: two trials' transcripts, or two sets of a case's transcripts.
pub(crate) enum Subject<'a> {
    Pair([&'a str; 2]),
    Set([&'a [&'a str]; 2]),
}

impl Subject<'_> {
    /// The dimensions the judge decides on this subject.
    fn dimensions(&self) -> &'static [Dimension] {
        match self {
            Subject::Pair(_) => &PAIR_DIMENSIONS,
            Subject::Set(_) => &SET_DIMENSIONS,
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

/// What one `record_verdict` call holds: a pick per asked dimension, and its reason.
struct ToolArguments {
    picks: Vec<Pick>,
    reason: String,
}

/// Judges side A of `subject` against side B in two calls, one after the other: A shown
/// first, then B shown first. `label` names the pair or set in each retry warning sent to
/// `report_warning` and in the error. An error is a failed call, a reply without a
/// `record_verdict` call, or arguments still invalid after the retry, and stops the comparison.
pub(crate) async fn decide(
    http_model: &HttpModel,
    subject: &Subject<'_>,
    label: &str,
    report_warning: &mut impl FnMut(&str),
) -> Result<Decision, String> {
    let dimensions = subject.dimensions();
    let mut call = async |first: usize| {
        ask(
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

/// One judge call on `user_text`. Invalid arguments get one retry with the error sent back as the
/// tool result.
async fn ask(
    http_model: &HttpModel,
    dimensions: &[Dimension],
    user_text: String,
    label: &str,
    report_warning: &mut impl FnMut(&str),
) -> Result<ToolArguments, String> {
    let tools = json!([build_tool(dimensions)]);
    let mut messages = vec![
        model::Message::System {
            content: PROMPT.to_string(),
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
        let error = match parse_arguments(&call.arguments, dimensions) {
            Ok(arguments) => return Ok(arguments),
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
fn build_tool(dimensions: &[Dimension]) -> Value {
    let pick = json!({ "type": "string", "enum": ["first", "second", "tie"] });
    let mut properties: serde_json::Map<String, Value> = (dimensions.iter())
        .map(|dimension| (dimension.to_string(), pick.clone()))
        .collect();
    properties.insert("reason".to_string(), json!({ "type": "string" }));
    let required: Vec<&String> = properties.keys().collect();
    tool::build_function(
        TOOL_ID,
        "Record which transcript or set is better on each dimension, and why.",
        &json!({
            "type": "object",
            "properties": properties,
            "required": required,
            "additionalProperties": false
        }),
    )
}

/// Parses a `record_verdict` call's arguments: valid JSON with each of `dimensions` set to
/// `first`, `second` or `tie`, and a `reason` string. The error says what is wrong, for the
/// judge to fix.
fn parse_arguments(arguments: &str, dimensions: &[Dimension]) -> Result<ToolArguments, String> {
    let value: Value = serde_json::from_str(arguments).map_err(|err| format!("not JSON: {err}"))?;
    let picks = (dimensions.iter())
        .map(
            |dimension| match value.get(dimension.as_str()).and_then(Value::as_str) {
                Some("first") => Ok(Pick::First),
                Some("second") => Ok(Pick::Second),
                Some("tie") => Ok(Pick::Tie),
                _ => Err(format!("{dimension} must be first, second or tie")),
            },
        )
        .collect::<Result<_, _>>()?;
    let reason = (value.get("reason").and_then(Value::as_str))
        .ok_or_else(|| "reason must be a string".to_string())?;
    Ok(ToolArguments {
        picks,
        reason: reason.to_string(),
    })
}

/// Writes each dimension and its verdict as one JSON object, in order.
fn serialize_as_map<S: Serializer>(
    verdicts: &[(Dimension, Verdict)],
    serializer: S,
) -> Result<S::Ok, S::Error> {
    serializer.collect_map(
        verdicts
            .iter()
            .map(|(dimension, verdict)| (dimension, verdict)),
    )
}
