//! The checks a trial's transcript must pass: every command the GM sent was accepted, and the
//! GM's speech holds each fact the case recalls and none it forbids. They read only the case
//! and the transcript, so one transcript always gives the same failures.

use spookery_protocol::{HostPayload, Speaker};

use crate::case::Case;
use crate::trial::TranscriptLine;

/// Which check a failure is from, as `result.json` and the printed line spell it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Check {
    /// The host refused a command the GM sent.
    Commands,
    /// The GM's speech lacks a fact the case recalls.
    Recall,
    /// The GM's speech holds a fact the case forbids.
    Forbid,
}

impl Check {
    /// The `check` word `result.json` holds.
    pub fn as_str(self) -> &'static str {
        match self {
            Check::Commands => "commands",
            Check::Recall => "recall",
            Check::Forbid => "forbid",
        }
    }
}

/// One way a trial fell short, as `result.json` holds it in `failures`:
/// `{"check": "recall", "detail": "\"oil\" is not in the GM's speech"}`.
pub struct Failure {
    /// The check that failed.
    pub check: Check,
    /// A short sentence that names the command and its refusal, or the fact.
    pub detail: String,
}

/// Every failure in `transcript` against `case`: refused commands first, in the order the GM
/// sent them, then missing recalled facts and present forbidden facts, in the case's order.
pub(crate) fn run(case: &Case, transcript: &[TranscriptLine]) -> Vec<Failure> {
    let speech = join_gm_speech(transcript);
    let is_spoken = |fact: &str| speech.contains(&fact.to_lowercase());
    let mut failures = find_refused_commands(transcript);
    for fact in case.recall.iter().filter(|fact| !is_spoken(fact)) {
        failures.push(Failure {
            check: Check::Recall,
            detail: format!("\"{fact}\" is not in the GM's speech"),
        });
    }
    for fact in case.forbid.iter().filter(|fact| is_spoken(fact)) {
        failures.push(Failure {
            check: Check::Forbid,
            detail: format!("\"{fact}\" is in the GM's speech"),
        });
    }
    failures
}

/// One `commands` failure for each reply that refuses a command the GM sent, naming the
/// command and the refusal with its code, as in `perceive refused: You cannot see that.
/// [UNSCOPED_PERCEIVE]`.
fn find_refused_commands(transcript: &[TranscriptLine]) -> Vec<Failure> {
    let find_command = |message_id: &String| {
        transcript.iter().find_map(|line| match line {
            TranscriptLine::Send(message) if message.id.as_ref() == Some(message_id) => {
                Some(message.payload.kind.as_str())
            }
            _ => None,
        })
    };
    (transcript.iter())
        .filter_map(|line| match line {
            TranscriptLine::Get(message) => match &message.payload {
                HostPayload::Refused(refusal) => {
                    let command = find_command(message.reply_to.as_ref()?)?;
                    Some(Failure {
                        check: Check::Commands,
                        detail: format!("{command} refused: {refusal}"),
                    })
                }
                _ => None,
            },
            TranscriptLine::Send(_) => None,
        })
        .collect()
}

/// The text of every speech the GM read from the GM or an NPC, lowercased, one per line.
/// Player speech is left out, so a GM never passes by echoing a player.
fn join_gm_speech(transcript: &[TranscriptLine]) -> String {
    let texts = transcript.iter().filter_map(|line| match line {
        TranscriptLine::Get(message) => match &message.payload {
            HostPayload::Say(speech) if matches!(speech.from, Speaker::Gm | Speaker::Npc(_)) => {
                Some(speech.text.to_lowercase())
            }
            _ => None,
        },
        TranscriptLine::Send(_) => None,
    });
    texts.collect::<Vec<_>>().join("\n")
}
