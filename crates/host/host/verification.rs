//! The host's verifications: run on the host's thread at each checkpoint, and reported on the host
//! console when one fails or cannot run, as is the divergence the pack opened with or closed with.
//! The session gives back each divergence once.

use std::io::Write;

use spookery_engine::{startup, Divergence, Reason};

use super::Host;

impl Host {
    /// Verify the lines past the last verified one, unless the session already keeps a
    /// divergence, and report on the host console when it fails or cannot run. Play goes on
    /// either way.
    pub(super) fn verify(&mut self) {
        if self.session.divergence().is_some() {
            return;
        }
        match startup::run_verification(&mut self.session) {
            Ok(Some(divergence)) => report_divergence(&mut *self.out, &divergence),
            Ok(None) => {}
            Err(code) => self.report_not_run(code),
        }
    }

    fn report_not_run(&mut self, code: Reason) {
        let _ = writeln!(self.out, "verification not run: {}", code.as_str());
        let _ = self.out.flush();
    }
}

/// Report `divergence` on the host console `out`.
pub(super) fn report_divergence(out: &mut dyn Write, divergence: &Divergence) {
    let _ = writeln!(out, "{}", divergence.render_live_report());
    let _ = out.flush();
}

#[cfg(test)]
mod tests {
    use std::fs;
    use std::path::Path;
    use std::time::Duration;

    use super::Host;
    use crate::heartbeat::Heartbeat;
    use spookery_engine::testing;

    fn read_verified_state_rev(pack: &Path) -> Option<u64> {
        let text = fs::read_to_string(pack.join("state/journal/verified_ref.json")).ok()?;
        let verified_ref: serde_json::Value = serde_json::from_str(&text).ok()?;
        verified_ref["state_rev"].as_u64()
    }

    #[test]
    fn a_later_checkpoint_after_a_pass_advances_verified_ref() {
        let pack = testing::copy_pack("docks", "later-checkpoint");
        testing::append(&pack.join("pack.yaml"), "checkpoint_every: 1\n");
        testing::match_save_to_pack(&pack);
        let (heartbeat, _) = Heartbeat::new(Duration::ZERO, Duration::ZERO);
        let (reconnect_timer_tx, _) = std::sync::mpsc::channel();
        let session = testing::resume(&pack);
        let asset_bundle = crate::assets::build_bundle(&session).unwrap().summary;
        let mut host = Host::new(
            session,
            asset_bundle,
            heartbeat,
            reconnect_timer_tx,
            Box::new(std::io::sink()),
        );
        for round_index in 1..=2 {
            testing::commit_round(&mut host.session, round_index);
            host.verify();
            let state_rev = host.session.world().state_rev;
            assert_eq!(read_verified_state_rev(&pack), Some(state_rev));
        }
        drop(host);
        let _ = fs::remove_dir_all(&pack);
    }
}
