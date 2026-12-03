//! The host's rules checks: one at a time on its own thread, recorded on the host's thread, and
//! said on the host console when one fails or cannot run.

use std::io::Write;
use std::sync::mpsc::Receiver;
use std::thread::JoinHandle;

use spookery_engine::{checker, startup};

use super::{Host, Request};

impl Host {
    /// Start the rules check of the lines past the last one on its own thread, unless one runs.
    pub(super) fn start_rules_check(&mut self) {
        let finished = (self.check_thread).take_if(|check_thread| check_thread.is_finished());
        self.join_check_thread(finished);
        if self.check_thread.is_some() {
            return;
        }
        let check = match startup::build_rules_check(&self.session) {
            Ok(Some(check)) => check,
            Ok(None) => return,
            Err(code) => return self.report_rules_check_not_run(code.as_str()),
        };
        let requests = self.requests.clone();
        self.check_thread = Some(std::thread::spawn(move || {
            let _ = requests.send(Request::RecordRulesCheck(check.run()));
        }));
    }

    /// Record a rules check that has run, and say on the host console when it failed. Play goes
    /// on either way.
    pub(super) fn record_rules_check(&mut self, verdict: checker::Verdict) {
        self.check_thread = None;
        match self.session.record_rules_check(verdict) {
            Ok(Some(failure)) => self.report_rules_check_failure(&failure),
            Ok(None) => {}
            Err(code) => self.report_rules_check_not_run(code.as_str()),
        }
    }

    /// Wait for the rules check thread, if one runs, and record what it sent. Other requests are
    /// dropped.
    pub(super) fn wait_for_rules_check(&mut self, rx: &Receiver<Request>) {
        let check_thread = self.check_thread.take();
        self.join_check_thread(check_thread);
        while let Ok(request) = rx.try_recv() {
            if let Request::RecordRulesCheck(verdict) = request {
                self.record_rules_check(verdict);
            }
        }
    }

    pub(super) fn report_rules_check_failure(&mut self, failure: &checker::Failure) {
        let _ = writeln!(self.out, "{failure}");
        let _ = self.out.flush();
    }

    /// Wait for `check_thread` to end, and say on the host console if it panicked.
    fn join_check_thread(&mut self, check_thread: Option<JoinHandle<()>>) {
        if check_thread.is_some_and(|check_thread| check_thread.join().is_err()) {
            self.report_rules_check_not_run("its thread panicked");
        }
    }

    fn report_rules_check_not_run(&mut self, reason: &str) {
        let _ = writeln!(self.out, "rules check not run: {reason}");
        let _ = self.out.flush();
    }
}
