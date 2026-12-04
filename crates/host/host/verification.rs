//! The host's verifications: one at a time on its own thread, recorded on the host's thread, and
//! said on the host console when one fails or cannot run.

use std::io::Write;
use std::panic::AssertUnwindSafe;
use std::sync::mpsc::Receiver;
use std::thread::JoinHandle;

use spookery_engine::{startup, verifier};

use super::{Host, Request};

impl Host {
    /// Start the verification of the lines past the last verified one on its own thread, unless
    /// one started whose verdict is not yet recorded.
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
    /// thread panicked. Play goes on either way.
    pub(super) fn record_verification(&mut self, verdict: Option<verifier::Verdict>) {
        let verification_thread = self.verification_thread.take();
        self.join_verification_thread(verification_thread);
        let Some(verdict) = verdict else {
            return self.report_verification_not_run("its thread panicked");
        };
        match self.session.record_verification(verdict) {
            Ok(Some(failure)) => self.report_verification_failure(&failure),
            Ok(None) => {}
            Err(code) => self.report_verification_not_run(code.as_str()),
        }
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

    pub(super) fn report_verification_failure(&mut self, failure: &verifier::Failure) {
        let _ = writeln!(self.out, "{failure}");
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
    use std::sync::mpsc;

    use spookery_engine::{testing, Presence};
    use tokio::sync::watch;

    use super::{Host, Request};

    #[test]
    fn a_finished_verification_thread_stays_until_its_verdict_is_recorded() {
        let pack = testing::copy_pack("docks", "one-verification");
        testing::append(&pack.join("pack.yaml"), "checkpoint_every: 1\n");
        testing::match_save_to_pack(&pack);
        let mut session = testing::resume(&pack);
        let wall = session.world().last_round_at.clone();
        session.play(&Presence::default(), &wall).unwrap();
        let (requests, rx) = mpsc::channel();
        let (idle, _idle_rx) = watch::channel(0);
        let mut host = Host::new(session, idle, requests, Box::new(std::io::sink()));

        host.start_verification();
        let thread = host.verification_thread.as_ref().expect("a thread started");
        while !thread.is_finished() {
            std::thread::yield_now();
        }
        let thread_id = thread.thread().id();
        let Ok(Request::RecordVerification(verdict)) = rx.try_recv() else {
            panic!("the verification sent no verdict");
        };
        host.start_verification();
        let stored_id = host
            .verification_thread
            .as_ref()
            .map(|thread| thread.thread().id());
        assert_eq!(stored_id, Some(thread_id));

        host.record_verification(verdict);
        assert!(host.verification_thread.is_none());
        drop(host);
        let _ = fs::remove_dir_all(&pack);
    }
}
