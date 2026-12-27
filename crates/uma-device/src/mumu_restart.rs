//! Shuts one MuMu instance down and starts it again.
//!
//! `MuMuManager control restart` reports success but only shuts down, so both halves are sent
//! here, and the state of the instance decides when each one is done.

use std::time::{Duration, Instant};

use serde::Deserialize;
use uma_core::DeviceError;

/// Android was up after 15 s on a normal computer.
const STEP_LIMIT: Duration = Duration::from_secs(120);
const POLL: Duration = Duration::from_secs(1);

/// The manager, reduced to what a restart needs. Every call names the one instance.
pub(crate) trait Manager {
    fn info(&self, index: &str) -> Result<Vec<u8>, DeviceError>;
    fn power(&self, index: &str, action: &str) -> Result<(), DeviceError>;
}

#[derive(Deserialize)]
struct State {
    index: String,
    is_process_started: bool,
    is_android_started: bool,
    #[serde(default)]
    player_state: Option<String>,
}

pub(crate) struct Restart<'a, M> {
    manager: &'a M,
    index: String,
    /// False once the player stopped, paused or took over.
    wanted: &'a dyn Fn() -> bool,
    limit: Duration,
    poll: Duration,
}

impl<'a, M: Manager> Restart<'a, M> {
    pub(crate) fn new(manager: &'a M, index: i32, wanted: &'a dyn Fn() -> bool) -> Self {
        Self { manager, index: index.to_string(), wanted, limit: STEP_LIMIT, poll: POLL }
    }

    /// `close` ends the old connection before the shutdown, `open` connects to the new process.
    pub(crate) fn run(
        &self,
        close: impl FnOnce(),
        mut open: impl FnMut() -> Result<(), DeviceError>,
    ) -> Result<(), DeviceError> {
        let before = self.state()?;
        self.check_wanted()?;
        close();
        if before.is_process_started {
            self.manager.power(&self.index, "shutdown")?;
        }
        self.wait("shutdown", |now| {
            if now.is_process_started { Err(DeviceError::Io("still running".into())) } else { Ok(()) }
        })?;
        self.check_wanted()?;
        self.manager.power(&self.index, "launch")?;
        self.wait("launch", |now| {
            // An app opened before the player is done starting is closed again.
            if now.is_android_started && now.player_state.is_none_or(|s| s == "start_finished") {
                open()
            } else {
                Err(DeviceError::Io("still starting".into()))
            }
        })
    }

    fn check_wanted(&self) -> Result<(), DeviceError> {
        if (self.wanted)() { Ok(()) } else { Err(DeviceError::InputCancelled) }
    }

    fn state(&self) -> Result<State, DeviceError> {
        let raw = self.manager.info(&self.index)?;
        let state: State = serde_json::from_slice(&raw)
            .map_err(|e| DeviceError::Io(format!("unreadable state of instance {}: {e}", self.index)))?;
        if state.index != self.index {
            return Err(DeviceError::Io(format!("asked for instance {}, got {}", self.index, state.index)));
        }
        Ok(state)
    }

    /// The manager may fail to answer in between, so only the limit ends the wait.
    fn wait(
        &self,
        step: &str,
        mut done: impl FnMut(State) -> Result<(), DeviceError>,
    ) -> Result<(), DeviceError> {
        let deadline = Instant::now() + self.limit;
        loop {
            self.check_wanted()?;
            let Err(missing) = self.state().and_then(&mut done) else { return Ok(()) };
            if Instant::now() >= deadline {
                return Err(DeviceError::Io(format!("{step} not finished after {:?}: {missing}", self.limit)));
            }
            std::thread::sleep(self.poll);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::cell::{Cell, RefCell};

    const ON: (bool, bool, &str) = (true, true, "start_finished");
    const OFF: (bool, bool, &str) = (false, false, "");

    /// Answers `info` from a list, the last entry for ever, and writes every call down.
    struct Fake {
        states: RefCell<Vec<(bool, bool, &'static str)>>,
        calls: RefCell<Vec<String>>,
        refuses: &'static str,
        answers_as: &'static str,
    }

    impl Fake {
        fn new(states: &[(bool, bool, &'static str)]) -> Self {
            let states = RefCell::new(states.iter().rev().copied().collect());
            Self { states, calls: Default::default(), refuses: "", answers_as: "2" }
        }

        fn note(&self, call: &str) { self.calls.borrow_mut().push(call.into()); }

        fn restart(&self, wanted: &dyn Fn() -> bool) -> Result<(), DeviceError> {
            let restart = Restart { limit: Duration::from_millis(40), poll: Duration::from_millis(1), ..Restart::new(self, 2, wanted) };
            restart.run(|| self.note("close"), || { self.note("open"); Ok(()) })
        }
    }

    impl Manager for Fake {
        fn info(&self, index: &str) -> Result<Vec<u8>, DeviceError> {
            assert_eq!(index, "2");
            let mut left = self.states.borrow_mut();
            let (process, android, player) = if left.len() > 1 { left.pop().unwrap() } else { left[0] };
            let mut state = serde_json::json!({
                "index": self.answers_as, "is_process_started": process, "is_android_started": android,
            });
            if !player.is_empty() { state["player_state"] = player.into(); }
            Ok(state.to_string().into_bytes())
        }

        fn power(&self, index: &str, action: &str) -> Result<(), DeviceError> {
            assert_eq!(index, "2", "only the connected instance");
            self.note(action);
            if action == self.refuses { Err(DeviceError::Io(format!("{action} refused"))) } else { Ok(()) }
        }
    }

    #[test]
    fn the_instance_is_off_before_it_is_started_and_ready_before_it_is_opened() {
        let fake = Fake::new(&[ON, ON, ON, OFF, OFF, (true, false, "starting"), (true, true, "starting"), (true, true, "starting"), ON]);
        fake.restart(&|| true).unwrap();
        assert_eq!(*fake.calls.borrow(), ["close", "shutdown", "launch", "open"]);
        assert_eq!(fake.states.borrow().len(), 1, "opened only in the last state");
        // An emulator that is already gone is only started.
        let fake = Fake::new(&[OFF, OFF, ON]);
        fake.restart(&|| true).unwrap();
        assert_eq!(*fake.calls.borrow(), ["close", "launch", "open"]);
    }

    #[test]
    fn every_failed_step_ends_the_restart_and_is_named() {
        for (states, refuses, calls, error) in [
            (&[ON][..], "shutdown", &["close", "shutdown"][..], "shutdown refused"),
            (&[ON], "", &["close", "shutdown"], "shutdown not finished"),
            (&[ON, OFF], "launch", &["close", "shutdown", "launch"], "launch refused"),
            (&[ON, OFF, (true, false, "starting")], "", &["close", "shutdown", "launch"], "launch not finished"),
        ] {
            let fake = Fake { refuses, ..Fake::new(states) };
            let got = fake.restart(&|| true).unwrap_err().to_string();
            assert!(got.contains(error), "{got}");
            assert_eq!(*fake.calls.borrow(), calls, "{error}");
        }
    }

    #[test]
    fn another_instance_in_the_answer_leaves_everything_alone() {
        let fake = Fake { answers_as: "0", ..Fake::new(&[ON]) };
        assert!(fake.restart(&|| true).unwrap_err().to_string().contains("got 0"));
        assert!(fake.calls.borrow().is_empty());
    }

    #[test]
    fn a_stop_at_any_moment_starts_nothing_more() {
        for (asked, calls) in [
            (0, &[][..]), (1, &["close", "shutdown"][..]), (2, &["close", "shutdown"]), (3, &["close", "shutdown"]),
            (4, &["close", "shutdown", "launch"]),
        ] {
            let fake = Fake::new(&[ON, ON, OFF, ON]);
            let left = Cell::new(asked);
            let wanted = || left.replace(left.get().max(1) - 1) > 0;
            assert!(matches!(fake.restart(&wanted), Err(DeviceError::InputCancelled)), "{asked}");
            assert_eq!(*fake.calls.borrow(), calls, "{asked}");
        }
    }
}
