//! The player commands and how each one runs, but `claim` and `release`.

use spookery_engine::{ActorId, Reason};

use super::dispatch::stamp_message;
use super::{commit_then_fast_forward, perceive_view, try_parse_args, Host};
use crate::connection::ConnId;
use crate::message_payload;
use crate::protocol::{
    is_built_in, Audience, ClientPayload, HostPayload, NoArgs, Role, SayArgs, VerbArgs,
};

impl Host {
    pub(super) fn handle_pc_command(
        &mut self,
        conn_id: ConnId,
        id: Option<String>,
        payload: ClientPayload,
    ) {
        let ClientPayload {
            kind: command,
            args,
        } = payload;
        let built_in = is_built_in(Role::Pc, &command);
        if !built_in && !self.verb_ids.contains(&command) {
            return self.reply(conn_id, id, HostPayload::Refused(Reason::Schema.into()));
        }
        if command == "claim" {
            return self.claim(conn_id, id, &args);
        }
        let Some(actor_id) = self
            .claims
            .get_pc_claim(conn_id)
            .map(|claim| claim.actor_id.clone())
        else {
            return self.reply(conn_id, id, HostPayload::Refused(Reason::ChoosePc.into()));
        };
        let presence = self.claims.build_presence();
        let payload = match command.as_str() {
            "release" if try_parse_args::<NoArgs>(&args).is_some() => {
                return self.release_claim(conn_id, id)
            }
            "say" => match try_parse_args::<SayArgs>(&args)
                .filter(|say_args| say_args.npc_id.is_none())
            {
                Some(SayArgs {
                    to: Some(to), text, ..
                }) => return self.say_as_pc(conn_id, id, &actor_id, &to, &text),
                _ => HostPayload::Refused(Reason::Schema.into()),
            },
            "look" if try_parse_args::<NoArgs>(&args).is_some() => {
                perceive_view(&self.session, &presence, &actor_id)
                    .unwrap_or_else(|code| HostPayload::Refused(code.into()))
            }
            "help" if try_parse_args::<NoArgs>(&args).is_some() => {
                match self.session.build_help(&presence, &actor_id) {
                    Ok(commands) => HostPayload::Help { commands },
                    Err(code) => HostPayload::Refused(code.into()),
                }
            }
            "map" if try_parse_args::<NoArgs>(&args).is_some() => {
                match self.session.build_map(&presence, &actor_id) {
                    Ok(areas) => HostPayload::Map { areas },
                    Err(code) => HostPayload::Refused(code.into()),
                }
            }
            "release" | "look" | "help" | "map" => HostPayload::Refused(Reason::Schema.into()),
            _ => match try_parse_args::<VerbArgs>(&args) {
                Some(verb_args) => {
                    return self.handle_verb(conn_id, id, &actor_id, &command, verb_args.target)
                }
                None => HostPayload::Refused(Reason::Schema.into()),
            },
        };
        self.reply(conn_id, id, payload);
    }

    fn say_as_pc(
        &mut self,
        conn_id: ConnId,
        id: Option<String>,
        actor_id: &ActorId,
        to: &Audience,
        text: &str,
    ) {
        let presence = self.claims.build_presence();
        match self.session.say_as_player(&presence, actor_id, to, text) {
            Ok(speech) => self.notify_recipients(&speech, Some((conn_id, id))),
            Err(refusal) => self.reply(conn_id, id, HostPayload::Refused(refusal)),
        }
    }

    /// With the GM claim held, even while its connection is gone, a verb waits for `commit`, and
    /// the GM hears it queued. Without one it commits its own round, and a busy PC's verb
    /// commits the rounds its action still needs. Either way the reply follows what the verb
    /// wrote.
    fn handle_verb(
        &mut self,
        conn_id: ConnId,
        id: Option<String>,
        actor_id: &ActorId,
        verb_id: &str,
        target: Option<String>,
    ) {
        let is_gm_claimed = self.claims.gm_claim.is_some();
        let presence = self.claims.build_presence();
        let target = target.filter(|target| !target.is_empty());
        let reply =
            match self
                .session
                .queue_player_verb(&presence, actor_id, verb_id, target.as_deref())
            {
                Ok((queued, target)) => HostPayload::Queued {
                    intent: queued.id,
                    actor_id: queued.actor_id,
                    verb_id: queued.verb_id,
                    target,
                },
                Err(refused) if !is_gm_claimed && refused.code == Reason::Busy => {
                    HostPayload::Refused(message_payload::build_refusal(&refused))
                }
                Err(refused) => {
                    return self.reply(
                        conn_id,
                        id,
                        HostPayload::Refused(message_payload::build_refusal(&refused)),
                    );
                }
            };
        if is_gm_claimed {
            let seq = self.next_seq();
            self.send_to_pc(actor_id, stamp_message(seq, id, reply.clone()));
            return self.send_to_gm(stamp_message(seq, None, reply));
        }
        match commit_then_fast_forward(&mut self.session, &presence) {
            Ok(outputs) => {
                self.reply(conn_id, id, reply);
                self.notify_after_rounds(&outputs);
            }
            Err(code) => {
                if let HostPayload::Queued { intent, .. } = &reply {
                    self.session.dequeue_intent(intent);
                }
                self.reply(conn_id, id, HostPayload::Refused(code.into()));
            }
        }
    }
}
