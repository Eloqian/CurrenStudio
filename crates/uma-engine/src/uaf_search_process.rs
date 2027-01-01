//! Runs the separate U.A.F. search program. One thread owns the process and answers one
//! question at a time, so a frame only ever looks whether the answer has arrived.

use std::io::{BufRead, BufReader, Write};
use std::path::{Path, PathBuf};
use std::process::{Child, ChildStdin, Command, Stdio};
use std::sync::Mutex;
use std::sync::mpsc::{Receiver, RecvTimeoutError, Sender, TryRecvError, channel};
use std::time::{Duration, Instant};

use serde::Deserialize;
use tracing::{info, warn};
use uma_brain::{UafSearch, UafSearchReply, UafSearchRequest};
use uma_core::{ProcessJobBinder, UafSearchSettings};

const INTERFACE_VERSION: u32 = 1;
const DEADLINE_MS: u64 = 20_000;
/// The program answers with its own timeout first. This one is for a program that hangs.
const REPLY_LIMIT: Duration = Duration::from_millis(DEADLINE_MS + 1_000);
const START_LIMIT: Duration = Duration::from_secs(15);
/// A crash or a timeout is asked again once, in a new process, with the same seed.
const ATTEMPTS: u8 = 2;
/// Every attempt starts the program anew and gets no answer. Longer than this no question takes.
pub(crate) const ANSWER_LIMIT_MS: u64 =
    ATTEMPTS as u64 * (START_LIMIT.as_millis() + REPLY_LIMIT.as_millis()) as u64;

type Answer = Result<UafSearchReply, String>;

struct Job {
    /// `None` only waits for the program to be ready.
    request: Option<UafSearchRequest>,
    answer: Sender<Answer>,
}

enum Event {
    Ask(Job),
    Settings(UafSearchSettings),
    Line(u64, String),
    Closed(u64),
    Quit,
}

#[derive(Debug)]
struct Asked {
    request: UafSearchRequest,
    answer: Receiver<Answer>,
    known: Option<Answer>,
}

#[derive(Debug)]
struct SearchState {
    settings: UafSearchSettings,
    asked: Option<Asked>,
}

#[derive(Debug)]
pub struct UafSearchProcess {
    revision: &'static str,
    events: Sender<Event>,
    state: Mutex<SearchState>,
}

impl UafSearchProcess {
    /// Starts the program and waits until it has proved its release and which network it runs.
    pub fn start(
        exe: &Path, model_sha256: &str, revision: &'static str, settings: UafSearchSettings,
    ) -> Result<Self, String> {
        let (events, inbox) = channel();
        let worker = Worker {
            exe: exe.to_owned(), model_sha256: model_sha256.to_owned(), revision, settings, events: events.clone(),
            link: None, generation: 0, job: None, attempts: 0, until: Instant::now(),
        };
        std::thread::Builder::new().name("uaf-search".into())
            .spawn(move || worker.run(&inbox))
            .map_err(|err| format!("uaf_search_thread: {err}"))?;
        let process = Self { revision, events, state: Mutex::new(SearchState { settings, asked: None }) };
        let (answer, ready) = channel();
        let _ = process.events.send(Event::Ask(Job { request: None, answer }));
        ready.recv().map_err(|_| "uaf_search_thread_ended".to_owned())??;
        Ok(process)
    }
}

impl Drop for UafSearchProcess {
    fn drop(&mut self) {
        let _ = self.events.send(Event::Quit);
    }
}

impl UafSearch for UafSearchProcess {
    fn revision(&self) -> &str {
        self.revision
    }

    fn set_search(&self, settings: UafSearchSettings) {
        // Serialize the switch with Ask. Dropping the receiver also discards an unread reply.
        let mut state = self.state.lock().expect("uaf search poisoned");
        if settings != state.settings {
            state.settings = settings;
            state.asked = None;
            let _ = self.events.send(Event::Settings(settings));
        }
    }

    fn poll(&self, request: &UafSearchRequest) -> Option<Answer> {
        let mut state = self.state.lock().expect("uaf search poisoned");
        if let Some(current) = state.asked.as_mut().filter(|a| &a.request == request) {
            if current.known.is_none() {
                current.known = match current.answer.try_recv() {
                    Ok(answer) => Some(answer),
                    Err(TryRecvError::Empty) => None,
                    Err(TryRecvError::Disconnected) => Some(Err("uaf_search_thread_ended".into())),
                };
            }
            let known = current.known.clone();
            // The same numbers are refused again. Any other failure is asked anew by a later start.
            if matches!(&known, Some(Err(reason)) if !reason.starts_with("uaf_search_invalid")) {
                state.asked = None;
            }
            return known;
        }
        let (sender, answer) = channel();
        let _ = self.events.send(Event::Ask(Job { request: Some(request.clone()), answer: sender }));
        state.asked = Some(Asked { request: request.clone(), answer, known: None });
        None
    }
}

struct Link {
    child: Child,
    /// Keeps the program at normal priority and ends it with this one.
    _job: uma_device::Win32JobObjectBinder,
    input: ChildStdin,
    ready: bool,
}

impl Drop for Link {
    fn drop(&mut self) {
        let _ = self.child.kill();
        let _ = self.child.wait();
    }
}

struct Worker {
    exe: PathBuf,
    model_sha256: String,
    revision: &'static str,
    settings: UafSearchSettings,
    events: Sender<Event>,
    link: Option<Link>,
    /// Lines of a program that was already replaced carry an older number.
    generation: u64,
    job: Option<Job>,
    attempts: u8,
    until: Instant,
}

#[derive(Deserialize)]
struct Ready {
    status: String,
    interface_version: u32,
    revision: String,
    schema: String,
    model_sha256: String,
    profile: String,
}

/// One round of the search. Every round plays the actions that are left further than the one before.
#[derive(Deserialize)]
struct Stage {
    ids: Vec<usize>,
    rank_score: Vec<f64>,
    #[serde(default)]
    forecast: Vec<f64>,
}

#[derive(Deserialize)]
struct Reply {
    prior: Option<usize>,
    id: Option<String>,
    status: String,
    action: Option<usize>,
    rollouts: Option<u32>,
    elapsed_ms: Option<u64>,
    #[serde(default)]
    stages: Vec<Stage>,
    race_loss: Option<f64>,
    #[serde(default)]
    missing: Vec<String>,
    error: Option<String>,
}

impl Worker {
    fn run(mut self, inbox: &Receiver<Event>) {
        loop {
            let event = if self.job.is_some() {
                match inbox.recv_timeout(self.until.saturating_duration_since(Instant::now())) {
                    Ok(event) => event,
                    Err(RecvTimeoutError::Timeout) => {
                        self.retry("uaf_search_no_answer");
                        continue;
                    }
                    Err(RecvTimeoutError::Disconnected) => return,
                }
            } else {
                let Ok(event) = inbox.recv() else { return };
                event
            };
            match event {
                Event::Quit => return,
                Event::Ask(job) => {
                    if self.job.is_some() {
                        // The board changed. The program cannot drop a question, so it is replaced.
                        self.link = None;
                    }
                    self.job = Some(job);
                    self.attempts = 0;
                    self.attempt();
                }
                Event::Settings(settings) => {
                    // The next poll owns the new question and starts the program with these settings.
                    self.settings = settings;
                    self.job = None;
                    self.link = None;
                }
                Event::Line(from, line) if from == self.generation && self.link.is_some() => self.read(&line),
                Event::Closed(from) if from == self.generation && self.link.is_some() => {
                    self.retry("uaf_search_exited");
                }
                Event::Line(..) | Event::Closed(_) => {}
            }
        }
    }

    fn finish(&mut self, answer: Answer) {
        if let Err(reason) = &answer {
            warn!("UAF search failed: {reason}");
        }
        if let Some(job) = self.job.take() {
            let _ = job.answer.send(answer);
        }
    }

    fn retry(&mut self, reason: &str) {
        self.link = None;
        if self.job.is_none() {
            return; // It ended between two questions. The next one starts it again.
        }
        if self.attempts >= ATTEMPTS {
            self.finish(Err(reason.to_owned()));
        } else {
            warn!("UAF search asked again: {reason}");
            self.attempt();
        }
    }

    fn attempt(&mut self) {
        self.attempts += 1;
        if self.link.is_none() {
            self.until = Instant::now() + START_LIMIT;
            if let Err(reason) = self.launch() {
                self.finish(Err(reason));
            }
        } else {
            self.send();
        }
    }

    fn launch(&mut self) -> Result<(), String> {
        let fail = |err: std::io::Error| format!("uaf_search_start: {err}");
        // It is a windowless program, so it needs no flag against a console window.
        let UafSearchSettings { profile, threads } = self.settings;
        let mut child = Command::new(&self.exe).args(["--threads", &threads.to_string(), "--profile", profile.argument()])
            .stdin(Stdio::piped()).stdout(Stdio::piped()).stderr(Stdio::piped())
            .spawn().map_err(fail)?;
        let job = uma_device::Win32JobObjectBinder::new()
            .and_then(|job| job.attach_pid(child.id()).map(|()| job))
            .map_err(|err| {
                let _ = child.kill();
                let _ = child.wait();
                format!("uaf_search_start: {err}")
            })?;
        let input = child.stdin.take().expect("piped stdin");
        let output = child.stdout.take().expect("piped stdout");
        let log = child.stderr.take().expect("piped stderr");
        self.link = Some(Link { child, _job: job, input, ready: false });
        self.generation += 1;
        let (generation, events) = (self.generation, self.events.clone());
        std::thread::Builder::new().name("uaf-search-out".into()).spawn(move || {
            for line in BufReader::new(output).lines() {
                let Ok(line) = line else { break };
                if events.send(Event::Line(generation, line)).is_err() { return; }
            }
            let _ = events.send(Event::Closed(generation));
        }).map_err(fail)?;
        std::thread::Builder::new().name("uaf-search-log".into()).spawn(move || {
            for line in BufReader::new(log).split(b'\n').map_while(Result::ok) {
                info!("UAF search: {}", String::from_utf8_lossy(&line).trim_end());
            }
        }).map_err(fail)?;
        Ok(())
    }

    fn send(&mut self) {
        let Some(job) = &self.job else { return };
        let Some(request) = &job.request else {
            self.finish(Ok(UafSearchReply { forecast: None, action: 0, behind: Vec::new(), race_loss: None, rollouts: 0, elapsed_ms: 0 }));
            return;
        };
        let seed = request.seed();
        let line = serde_json::json!({
            "cmd": "solve", "id": id(seed), "seed": seed.to_string(), "deadline_ms": DEADLINE_MS, "trace": true, "race": request.race,
            "features": request.features, "meta": request.meta,
        });
        self.until = Instant::now() + REPLY_LIMIT;
        let link = self.link.as_mut().expect("running search");
        if let Err(err) = writeln!(link.input, "{line}").and_then(|()| link.input.flush()) {
            self.retry(&format!("uaf_search_write: {err}"));
        }
    }

    fn read(&mut self, line: &str) {
        let link = self.link.as_mut().expect("running search");
        if !link.ready {
            match check_ready(line, &self.model_sha256, self.revision, self.settings.profile.argument()) {
                Ok(()) => {
                    link.ready = true;
                    self.send();
                }
                Err(reason) => {
                    self.link = None;
                    self.finish(Err(reason));
                }
            }
            return;
        }
        let Some(request) = self.job.as_ref().and_then(|job| job.request.as_ref()) else { return };
        match parse_reply(line, &id(request.seed())) {
            Ok(Some(reply)) => self.finish(Ok(reply)),
            Ok(None) => self.retry("uaf_search_timeout"),
            Err(reason) => self.finish(Err(reason)),
        }
    }
}

fn id(seed: u64) -> String {
    format!("{seed:016x}")
}

fn check_ready(line: &str, model_sha256: &str, revision: &str, profile: &str) -> Result<(), String> {
    let ready: Ready = serde_json::from_str(line).map_err(|err| format!("uaf_search_handshake: {err}"))?;
    if ready.status != "ready" || ready.interface_version != INTERFACE_VERSION || ready.revision != revision
        || ready.schema != uma_brain::UAF_NN_V2_SCHEMA_VERSION
    {
        return Err(format!("uaf_search_version: {} {} {}", ready.revision, ready.interface_version, ready.schema));
    }
    if !ready.model_sha256.eq_ignore_ascii_case(model_sha256) {
        return Err("uaf_search_other_network".into());
    }
    if ready.profile != profile {
        return Err(format!("uaf_search_other_profile: {}", ready.profile));
    }
    Ok(())
}

/// The old search program has no forecast. Its decisions are still usable.
fn forecast(reply: &Reply) -> Option<uma_brain::uaf_search::UafForecast> {
    let prior = reply.prior?;
    let last = reply.stages.last()?;
    let baseline = *last.forecast.get(last.ids.iter().position(|&id| id == prior)?)?;
    let mut gains = Vec::new();
    for stage in reply.stages.iter().rev() {
        let p = stage.ids.iter().position(|&id| id == prior)?;
        let base_score = *stage.rank_score.get(p)?;
        for (&id, &score) in stage.ids.iter().zip(&stage.rank_score) {
            let action = uma_core::UafAction::from_index(id)?;
            if !gains.iter().any(|(a, _)| *a == action) {
                gains.push((action, score - base_score));
            }
        }
    }
    Some(uma_brain::uaf_search::UafForecast { baseline, gains })
}

/// Every action in the last round it took part in, against the chosen one in that same round.
fn behind(stages: &[Stage], chosen: usize) -> Vec<(usize, f64)> {
    let mut found: Vec<(usize, f64)> = Vec::new();
    for stage in stages.iter().rev() {
        let scores = || stage.ids.iter().copied().zip(stage.rank_score.iter().copied());
        let Some((_, best)) = scores().find(|(id, _)| *id == chosen) else { continue };
        for (id, score) in scores() {
            if found.iter().all(|(seen, _)| *seen != id) {
                found.push((id, (best - score).max(0.)));
            }
        }
    }
    found
}

/// `Ok(None)` is the program's own timeout.
fn parse_reply(line: &str, id: &str) -> Result<Option<UafSearchReply>, String> {
    let reply: Reply = serde_json::from_str(line).map_err(|err| format!("uaf_search_reply: {err}"))?;
    if reply.id.as_deref() != Some(id) {
        return Err("uaf_search_other_question".into());
    }
    match (reply.status.as_str(), reply.action, reply.rollouts, reply.elapsed_ms) {
        ("ok", Some(action), Some(rollouts), Some(elapsed_ms)) =>
            Ok(Some(UafSearchReply {
                forecast: forecast(&reply), action, behind: behind(&reply.stages, action),
                race_loss: reply.race_loss, rollouts, elapsed_ms,
            })),
        ("timeout", ..) => Ok(None),
        ("missing", ..) => Err(format!("uaf_input_incomplete:{}", reply.missing.join(","))),
        (status, ..) => Err(format!("uaf_search_{status}: {}", reply.error.unwrap_or_default())),
    }
}

#[cfg(test)]
#[path = "uaf_search_process_tests.rs"]
mod tests;
