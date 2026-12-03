//! The host's verifications: one at a time on its own thread, recorded on the host's thread, and
//! said on the host console when one fails or cannot run.

use std::io::Write;
use std::sync::mpsc::Receiver;
use std::thread::JoinHandle;

use spookery_engine::{startup, verifier};

use super::{Host, Request};

impl Host {
    /// Start the verification of the lines past the last verified one on its own thread, unless
    /// one runs.
    pub(super) fn start_verification(&mut self) {
        let finished = (self.verification_thread).take_if(|thread| thread.is_finished());
        self.join_verification_thread(finished);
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
            let _ = requests.send(Request::RecordVerification(verification.run()));
        }));
    }

    /// Record a verification that has run, and say on the host console when it failed. Play goes
    /// on either way.
    pub(super) fn record_verification(&mut self, verdict: verifier::Verdict) {
        self.verification_thread = None;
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
