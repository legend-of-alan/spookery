//! The checks a trial's transcript must pass: every command the GM sent was accepted, and the
//! GM's speech holds each fact the case recalls and none it forbids. They read only the case
//! and the transcript, so one transcript always gives the same failures.

use spookery_protocol::{HostPayload, Speaker};

use crate::case::Case;
use crate::trial::TranscriptLine;

/// Which check a failure is from, as `result.json` and the printed line spell it.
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
    pub fn as_str(&self) -> &'static str {
        match self {
            Check::Commands => "commands",
            Check::Recall => "recall",
            Check::Forbid => "forbid",
        }
    }
}

/// One way a trial fell short.
pub struct Failure {
    /// The check that failed.
    pub check: Check,
    /// A short sentence that names the command and its refusal, or the fact.
    pub detail: String,
}

/// Every failure in `transcript` against `case`: refusals first, in the order the GM read
/// them, then missing recalled facts and present forbidden facts, in the case's order.
pub(crate) fn run(case: &Case, transcript: &[TranscriptLine]) -> Vec<Failure> {
    let speech = join_gm_speech(transcript);
    let is_spoken = |fact: &str| speech.contains(&fact.to_lowercase());
    let mut failures = find_command_failures(transcript);
    for fact in case.recalled_facts.iter().filter(|fact| !is_spoken(fact)) {
        failures.push(Failure {
            check: Check::Recall,
            detail: format!("\"{fact}\" is not in the GM's speech"),
        });
    }
    for fact in case.forbidden_facts.iter().filter(|fact| is_spoken(fact)) {
        failures.push(Failure {
            check: Check::Forbid,
            detail: format!("\"{fact}\" is in the GM's speech"),
        });
    }
    failures
}

/// The text of every speech the GM read from the GM or an NPC, lowercased, one per line.
/// Leaves out player speech.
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

/// One `commands` failure for each refusal the GM read, in order. A refusal of a command the
/// GM sent names that command and the refusal with its code, as in `perceive refused: You
/// cannot see that. [UNSCOPED_PERCEIVE]`. Any other refusal shows only the refusal, as in
/// `refused: You cannot see that. [UNSCOPED_PERCEIVE]`.
fn find_command_failures(transcript: &[TranscriptLine]) -> Vec<Failure> {
    let find_command_kind = |message_id: &String| {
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
                    let command_kind = (message.reply_to.as_ref()).and_then(find_command_kind);
                    let detail = match command_kind {
                        Some(command_kind) => format!("{command_kind} refused: {refusal}"),
                        None => format!("refused: {refusal}"),
                    };
                    Some(Failure {
                        check: Check::Commands,
                        detail,
                    })
                }
                _ => None,
            },
            TranscriptLine::Send(_) => None,
        })
        .collect()
}
