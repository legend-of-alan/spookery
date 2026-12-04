//! The host's verifications: one at a time on its own thread, recorded on the host's thread, and
//! said on the host console when one fails or cannot run.

use std::io::Write;
use std::panic::AssertUnwindSafe;
use std::sync::mpsc::Receiver;
use std::thread::JoinHandle;

use spookery_engine::verification::rounds;
use spookery_engine::{startup, Divergence};

use super::{Host, Request};

impl Host {
    /// Start the verification of the lines past the last verified one on its own thread, unless
    /// one started whose verdict is not yet recorded. The host starts again once it records that
    /// verdict as passed, so lines a skipped start would have verified are verified then.
    pub(super) fn start_verification(&mut self) {
        if self.verification_thread.is_some() {
            return;
        }
        let verification = match startup::build_verification(&self.session) {
            Ok(Some(verification)) => verification,
            Ok(None) => return,
            Err(code) => return self.report_verification_not_run(code.as_str()),
        };
        let requests = self.requests.clone();
        self.verification_thread = Some(std::thread::spawn(move || {
            let verdict = std::panic::catch_unwind(AssertUnwindSafe(|| verification.run()));
            let _ = requests.send(Request::RecordVerification(verdict.ok()));
        }));
    }

    /// Record a verification that has run, and say on the host console when it failed or its
    /// thread panicked. Play goes on either way. Returns whether it passed.
    pub(super) fn record_verification(&mut self, verdict: Option<rounds::Verdict>) -> bool {
        let verification_thread = self.verification_thread.take();
        self.join_verification_thread(verification_thread);
        let Some(verdict) = verdict else {
            self.report_verification_not_run("its thread panicked");
            return false;
        };
        match self.session.record_verification(verdict) {
            Ok(Some(divergence)) => self.report_divergence(&divergence),
            Ok(None) => return true,
            Err(code) => self.report_verification_not_run(code.as_str()),
        }
        false
    }

    /// Wait for the verification thread, if one runs, and record what it sent. Other requests are
    /// dropped.
    pub(super) fn wait_for_verification(&mut self, rx: &Receiver<Request>) {
        let verification_thread = self.verification_thread.take();
        self.join_verification_thread(verification_thread);
        while let Ok(request) = rx.try_recv() {
            if let Request::RecordVerification(verdict) = request {
                self.record_verification(verdict);
            }
        }
    }

    pub(super) fn report_divergence(&mut self, divergence: &Divergence) {
        let _ = writeln!(self.out, "{}", divergence.render_live_report());
        let _ = self.out.flush();
    }

    /// Wait for `verification_thread` to end, and say on the host console if it panicked.
    fn join_verification_thread(&mut self, verification_thread: Option<JoinHandle<()>>) {
        if verification_thread.is_some_and(|thread| thread.join().is_err()) {
            self.report_verification_not_run("its thread panicked");
        }
    }

    fn report_verification_not_run(&mut self, reason: &str) {
        let _ = writeln!(self.out, "verification not run: {reason}");
        let _ = self.out.flush();
    }
}

#[cfg(test)]
mod tests {
    use std::fs;
    use std::path::{Path, PathBuf};
    use std::sync::mpsc::{self, Receiver, Sender};
    use std::time::{Duration, Instant};

    use spookery_engine::{testing, Presence};
    use tokio::sync::watch;

    use super::{Host, Request};

    /// A host on a docks copy that commits a checkpoint every round, after one round, with its
    /// verification started and its thread finished. Its verdict waits unrecorded in the channel.
    fn start_host_verification(label: &str) -> (Host, Sender<Request>, Receiver<Request>, PathBuf) {
        let pack = testing::copy_pack("docks", label);
        testing::append(&pack.join("pack.yaml"), "checkpoint_every: 1\n");
        testing::match_save_to_pack(&pack);
        let session = testing::resume(&pack);
        let (requests, rx) = mpsc::channel();
        let (idle, _) = watch::channel(0);
        let mut host = Host::new(session, idle, requests.clone(), Box::new(std::io::sink()));
        play_round(&mut host);
        host.start_verification();
        let thread = host.verification_thread.as_ref().expect("a thread started");
        while !thread.is_finished() {
            std::thread::yield_now();
        }
        (host, requests, rx, pack)
    }

    fn play_round(host: &mut Host) {
        let wall = host.session.world().last_round_at.clone();
        host.session.play(&Presence::default(), &wall).unwrap();
    }

    /// Whether `verified_ref.json` names `state_rev` within 20 s.
    fn wait_for_verified_state_rev(pack: &Path, state_rev: u64) -> bool {
        let verified_ref_file = pack.join("state/journal/verified_ref.json");
        let start = Instant::now();
        while start.elapsed() < Duration::from_secs(20) {
            let text = fs::read_to_string(&verified_ref_file).unwrap_or_default();
            let verified: serde_json::Value = serde_json::from_str(&text).unwrap_or_default();
            if verified["state_rev"].as_u64() == Some(state_rev) {
                return true;
            }
            std::thread::sleep(Duration::from_millis(10));
        }
        false
    }

    #[test]
    fn a_finished_verification_thread_stays_until_its_verdict_is_recorded() {
        let (mut host, _requests, rx, pack) = start_host_verification("one-verification");
        let thread_id = host.verification_thread.as_ref().unwrap().thread().id();
        let Ok(Request::RecordVerification(verdict)) = rx.try_recv() else {
            panic!("the verification sent no verdict");
        };
        host.start_verification();
        let stored_id = host
            .verification_thread
            .as_ref()
            .map(|thread| thread.thread().id());
        assert_eq!(stored_id, Some(thread_id));

        assert!(host.record_verification(verdict));
        assert!(host.verification_thread.is_none());
        drop(host);
        let _ = fs::remove_dir_all(&pack);
    }

    #[test]
    fn checkpoints_committed_while_a_verification_runs_are_verified_when_its_verdict_is_recorded() {
        let (mut host, requests, rx, pack) = start_host_verification("verify-after-record");
        play_round(&mut host);
        host.start_verification();
        play_round(&mut host);
        host.start_verification();
        let state_rev = host.session.world().state_rev;
        let watched_pack = pack.clone();
        let watcher = std::thread::spawn(move || {
            let reached = wait_for_verified_state_rev(&watched_pack, state_rev);
            let _ = requests.send(Request::Stop);
            reached
        });
        assert!(host.run(rx).is_ok());
        assert!(
            watcher.join().unwrap(),
            "verified_ref.json did not reach state_rev {state_rev} while the host ran"
        );
        let _ = fs::remove_dir_all(&pack);
    }
}
