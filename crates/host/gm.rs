//! The GM commands and how each one runs.

use serde_json::{Map, Value};
use spookery_engine::{tape, ActorId, Presence, Reason};

use super::host::commit_then_fast_forward;
use super::message_payload;
use crate::protocol::{
    parse_args, CommitArgs, HostPayload, NoArgs, PerceiveArgs, PerceiveScope, QueueArgs, SayArgs,
};

/// Sent from a GM command's run back to the host, which answers the GM and updates its claims.
pub(super) struct Reply {
    pub(super) payload: HostPayload,
    /// The speech this command put on the tape. The host sends it to its recipients,
    /// and the GM's copy is the reply.
    pub(super) speech: Option<tape::Line>,
    /// The GM claim is released once this reply is sent.
    pub(super) release_claim: bool,
    /// Rounds this command committed, the queued round first.
    pub(super) outputs: Vec<spookery_engine::round::Output>,
}

impl Reply {
    fn new(payload: HostPayload) -> Self {
        Self {
            payload,
            speech: None,
            release_claim: false,
            outputs: Vec::new(),
        }
    }

    /// The reply to a refused command.
    pub(super) fn refused(code: Reason) -> Self {
        Self::new(HostPayload::Refused(code.into()))
    }
}

/// Run one GM command but `claim`, which the host runs itself. `presence` is which PCs are
/// claimed. A command that is not one of these is `SCHEMA`.
pub(super) fn run(
    session: &mut spookery_engine::Session,
    presence: &Presence,
    command: &str,
    args: &Map<String, Value>,
) -> Result<Reply, Reason> {
    let args = Some(args);
    match command {
        "status" => status(session, presence, args),
        "perceive" => perceive(session, presence, args),
        "queue" => queue(session, presence, args),
        "say" => say(session, presence, args),
        "commit" => commit(session, presence, args),
        "release" => release(args),
        _ => Err(Reason::Schema),
    }
}

/// GM `say`. `from` is the GM, or the NPC `as` names. A supplied `from` appends nothing.
fn say(
    session: &mut spookery_engine::Session,
    presence: &Presence,
    arguments: Option<&Map<String, Value>>,
) -> Result<Reply, Reason> {
    let args: SayArgs = parse_args(arguments).map_err(|_| Reason::Schema)?;
    let npc_id = args.npc_id.as_deref().map(ActorId::from);
    let speech = session.say_as_gm(presence, npc_id.as_ref(), args.to.as_ref(), &args.text)?;
    let mut reply = Reply::new(HostPayload::Say(message_payload::build_speech(
        &speech, true,
    )));
    reply.speech = Some(speech);
    Ok(reply)
}

fn release(arguments: Option<&Map<String, Value>>) -> Result<Reply, Reason> {
    parse_args::<NoArgs>(arguments).map_err(|_| Reason::Schema)?;
    Ok(Reply {
        release_claim: true,
        ..Reply::new(HostPayload::Released)
    })
}

/// Without `include_round` only an empty queue commits, and it commits no round.
fn commit(
    session: &mut spookery_engine::Session,
    presence: &Presence,
    arguments: Option<&Map<String, Value>>,
) -> Result<Reply, Reason> {
    let include_round = parse_args::<CommitArgs>(arguments)
        .map_err(|_| Reason::Schema)?
        .include_round;
    if !session.queued_intents().is_empty() && !include_round {
        return Err(Reason::NotInSpec);
    }
    let outputs = if include_round {
        commit_then_fast_forward(session, presence)?
    } else {
        Vec::new()
    };
    let payload = message_payload::build_committed(
        session.world().state_rev,
        &presence.actors_present,
        &outputs,
    );
    Ok(Reply {
        outputs,
        ..Reply::new(payload)
    })
}

fn perceive(
    session: &mut spookery_engine::Session,
    presence: &Presence,
    arguments: Option<&Map<String, Value>>,
) -> Result<Reply, Reason> {
    let args: PerceiveArgs = parse_args(arguments).map_err(|_| Reason::Schema)?;
    let payload = match args.scope.ok_or(Reason::UnscopedPerceive)? {
        PerceiveScope::World => HostPayload::WorldView(session.perceive_world()?),
        PerceiveScope::Place(id) => HostPayload::PlaceView(session.perceive_place(&id)?),
        PerceiveScope::Actor(id) => message_payload::build_view(&session.perceive(presence, &id)?),
    };
    Ok(Reply::new(payload))
}

fn status(
    session: &mut spookery_engine::Session,
    presence: &Presence,
    arguments: Option<&Map<String, Value>>,
) -> Result<Reply, Reason> {
    parse_args::<NoArgs>(arguments).map_err(|_| Reason::Schema)?;
    Ok(Reply::new(read_status(session, presence)))
}

/// The `status` payload: the claims, the queue and who the round waits for.
pub(super) fn read_status(
    session: &mut spookery_engine::Session,
    presence: &Presence,
) -> HostPayload {
    message_payload::build_status(
        session.world(),
        presence,
        session.queued_intents(),
        &session.list_waiting_actors(presence),
    )
}

/// A PC a player holds takes only that player's verbs, so the GM's is `ACTOR_MISMATCH`.
fn queue(
    session: &mut spookery_engine::Session,
    presence: &Presence,
    arguments: Option<&Map<String, Value>>,
) -> Result<Reply, Reason> {
    let args: QueueArgs = parse_args(arguments).map_err(|_| Reason::Schema)?;
    if let Some(actor_id) = &args.actor_id {
        if presence
            .actors_present
            .iter()
            .any(|id| id == actor_id.as_str())
        {
            return Err(Reason::ActorMismatch);
        }
    }
    let target = args.target.clone().filter(|target| !target.is_empty());
    let new_id = || Ok(uuid::Uuid::new_v4().to_string());
    let queued = session.queue_gm_intent(presence, args, new_id)?;
    Ok(Reply::new(HostPayload::Queued {
        intent: queued.id,
        actor_id: queued.actor_id,
        verb_id: queued.verb_id,
        target,
    }))
}
