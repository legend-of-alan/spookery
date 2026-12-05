//! The host's verifications: run on the host's thread at each checkpoint, and reported on the host
//! console when one fails or cannot run. A divergence is reported once in a process.

use std::io::Write;

use spookery_engine::{startup, Divergence, Reason};

use super::Host;

impl Host {
    /// Verify the lines past the last verified one, unless a divergence was already reported in
    /// this process, and report on the host console when it fails or cannot run. Play goes on
    /// either way.
    pub(super) fn verify(&mut self) {
        if self.reported_divergence.is_some() {
            return;
        }
        match startup::run_verification(&self.session) {
            Ok(Some(divergence)) => self.report_divergence(divergence),
            Ok(None) => {}
            Err(code) => self.report_not_run(code),
        }
    }

    /// Report `divergence` on the host console, unless it is the divergence already reported.
    pub(crate) fn report_divergence(&mut self, divergence: Divergence) {
        if self.reported_divergence.as_ref() == Some(&divergence) {
            return;
        }
        let _ = writeln!(self.out, "{}", divergence.render_live_report());
        let _ = self.out.flush();
        self.reported_divergence = Some(divergence);
    }

    fn report_not_run(&mut self, code: Reason) {
        let _ = writeln!(self.out, "verification not run: {}", code.as_str());
        let _ = self.out.flush();
    }
}

#[cfg(test)]
mod tests {
    use std::fs;
    use std::path::Path;

    use spookery_engine::{testing, Presence};
    use tokio::sync::watch;

    use super::Host;

    fn play_round(host: &mut Host) {
        let wall = host.session.world().last_round_at.clone();
        host.session.play(&Presence::default(), &wall).unwrap();
    }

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
        let (wake_timer_restart_tx, _) = watch::channel(0);
        let mut host = Host::new(
            testing::resume(&pack),
            wake_timer_restart_tx,
            Box::new(std::io::sink()),
        );
        for _ in 0..2 {
            play_round(&mut host);
            host.verify();
            let state_rev = host.session.world().state_rev;
            assert_eq!(read_verified_state_rev(&pack), Some(state_rev));
        }
        drop(host);
        let _ = fs::remove_dir_all(&pack);
    }
}
