use std::collections::HashMap;
use std::fmt;
use std::future::{Future, pending};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::time::Duration;

use async_trait::async_trait;
use porthmos_audit::{Actor, Entry, Outcome};
use porthmos_ops::{Grant, Grants, OWNER_ROLE, Operation, Subject, SubjectKind};
use porthmos_redact::{PathRules, Redaction, redact_bytes, redact_text};
use porthmos_vfs::CommandRunner;
use serde_json::Value;
use tokio::sync::{Semaphore, oneshot};
use tokio::time::{Instant, timeout};

use crate::arguments::ArgumentError;
use crate::desk::Desk;
use crate::registry::{Registry, ToolInfo};
use crate::sink::{AuditSink, SinkError};
use crate::tool::{FollowUp, Tool, ToolContext, ToolError, ToolOutput};
use porthmos_ops::Caution;
use porthmos_ops::{CommandRules, Ruling, is_read_only};
use porthmos_ops::{Decision, DenyReason, Mode, Policy, Risk, Tier};

mod summary;

use summary::{environment, label, readable, safe_error, summary};

pub const CALLS_PER_CONNECTION: usize = 4;
const DESCRIBE_TIMEOUT: Duration = Duration::from_secs(10);
const ERROR_OUTPUT_BYTES: usize = 8 * 1024;

#[derive(Clone, PartialEq, Eq)]
pub struct ConsentRequest {
    pub tool: String,
    pub connection: String,
    pub tier: Tier,
    pub arguments: String,
    pub command: String,
    pub caution: Option<Caution>,
    pub rememberable: bool,
    pub elevated: bool,
    pub follow_up: FollowUp,
}

impl fmt::Debug for ConsentRequest {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter
            .debug_struct("ConsentRequest")
            .field("tool", &self.tool)
            .field("connection", &self.connection)
            .field("tier", &self.tier)
            .field("caution", &self.caution)
            .field("rememberable", &self.rememberable)
            .field("elevated", &self.elevated)
            .finish_non_exhaustive()
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ConsentAnswer {
    Declined,
    Approved,
    Remembered,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ApprovedBy {
    Owner,
    Remembered,
    AllowMode,
    Rule,
}

impl ApprovedBy {
    fn note(self) -> &'static str {
        match self {
            Self::Owner => "; by owner",
            Self::Remembered => "; by remembered",
            Self::AllowMode => "; by allow mode",
            Self::Rule => "; by allow rule",
        }
    }
}

#[async_trait]
pub trait Consent: Send + Sync {
    async fn ask(&self, request: &ConsentRequest) -> ConsentAnswer;

    fn dispatching(&self, _approved: ApprovedBy) {}
}

pub struct Call<'a> {
    pub subject: Subject,
    pub connection: &'a str,
    pub tier: Option<Tier>,
    pub tool: &'a str,
    pub arguments: Value,
    pub runner: Option<&'a dyn CommandRunner>,
    pub rules: &'a PathRules,
    pub desk: Option<&'a dyn Desk>,
    pub timeout: Option<Duration>,
    pub output_cap: Option<usize>,
    pub mode: Option<Mode>,
    pub cancel: oneshot::Receiver<()>,
}

#[derive(Clone, Default, PartialEq, Eq)]
pub struct ToolResult {
    pub text: String,
    pub truncated: bool,
    pub redactions: usize,
    pub status: Option<u32>,
    pub stderr: String,
}

impl fmt::Debug for ToolResult {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter
            .debug_struct("ToolResult")
            .field("text_bytes", &self.text.len())
            .field("truncated", &self.truncated)
            .field("redactions", &self.redactions)
            .field("status", &self.status)
            .finish_non_exhaustive()
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum BrokerError {
    UnknownTool,
    BadArguments(ArgumentError),
    Denied(DenyReason),
    Unsupported,
    Declined,
    AuditUnavailable,
    AuditWriteFailed,
    TimedOut,
    Cancelled,
    Withheld,
    OutcomeUnknown,
    Failed(String),
}

impl fmt::Display for BrokerError {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::UnknownTool => write!(formatter, "the tool is not known"),
            Self::BadArguments(error) => write!(formatter, "the arguments are not valid: {error}"),
            Self::Denied(reason) => write!(formatter, "the policy denied the call: {}", reason.as_str()),
            Self::Unsupported => write!(formatter, "this connection cannot run tools"),
            Self::Declined => write!(formatter, "the call was declined"),
            Self::AuditUnavailable => write!(formatter, "the audit log could not be written, so nothing ran"),
            Self::AuditWriteFailed => {
                write!(formatter, "the audit log could not record the result, so it was discarded")
            }
            Self::TimedOut => write!(formatter, "the call timed out"),
            Self::Cancelled => write!(formatter, "the call was cancelled"),
            Self::Withheld => write!(formatter, "the result was withheld"),
            Self::OutcomeUnknown => write!(formatter, "the outcome of the command is unknown"),
            Self::Failed(reason) => write!(formatter, "the tool failed: {reason}"),
        }
    }
}

impl std::error::Error for BrokerError {}

pub struct Broker {
    registry: Registry,
    policy: Policy,
    audit: Arc<dyn AuditSink>,
    consent: Arc<dyn Consent>,
    consent_timeout: Duration,
    slots: Mutex<HashMap<String, Arc<Semaphore>>>,
    grants: std::sync::RwLock<Grants>,
    commands: std::sync::RwLock<CommandRules>,
    connection_commands: std::sync::RwLock<HashMap<String, CommandRules>>,
}

struct Trail<'a> {
    audit: &'a dyn AuditSink,
    actor: Actor,
    action: String,
    connection: &'a str,
    environment: &'static str,
    summary: String,
    started: Instant,
    requested: AtomicBool,
    sent: AtomicBool,
    finished: AtomicBool,
}

impl Trail<'_> {
    fn write(&self, outcome: Outcome, output_bytes: usize, redactions: usize) -> Result<(), SinkError> {
        let lost = matches!(outcome, Outcome::Cancelled | Outcome::Failed | Outcome::Denied);
        let mut summary = self.summary.clone();
        if lost && self.sent.load(Ordering::SeqCst) {
            summary.push_str("; outcome unknown");
        }
        self.audit.append(Entry {
            actor: self.actor.clone(),
            action: self.action.clone(),
            connection: self.connection.to_string(),
            environment: self.environment.to_string(),
            outcome,
            summary,
            duration_ms: u64::try_from(self.started.elapsed().as_millis()).unwrap_or(u64::MAX),
            output_bytes: output_bytes as u64,
            redactions: u32::try_from(redactions).unwrap_or(u32::MAX),
        })
    }

    fn request(&self) -> Result<(), SinkError> {
        self.write(Outcome::Requested, 0, 0)?;
        self.requested.store(true, Ordering::SeqCst);
        Ok(())
    }

    fn close(&self, outcome: Outcome, output_bytes: usize, redactions: usize) -> Result<(), SinkError> {
        self.finished.store(true, Ordering::SeqCst);
        self.write(outcome, output_bytes, redactions)
    }

    fn denied(&self, error: BrokerError) -> BrokerError {
        match self.write(Outcome::Denied, 0, 0) {
            Ok(()) => error,
            Err(SinkError) => BrokerError::AuditUnavailable,
        }
    }

    fn finish(&self, outcome: Outcome, error: BrokerError) -> BrokerError {
        match self.close(outcome, 0, 0) {
            Ok(()) => error,
            Err(SinkError) => BrokerError::AuditWriteFailed,
        }
    }
}

impl Drop for Trail<'_> {
    fn drop(&mut self) {
        if self.requested.load(Ordering::SeqCst) && !self.finished.load(Ordering::SeqCst) {
            let outcome = if std::thread::panicking() { Outcome::Failed } else { Outcome::Cancelled };
            let _ = self.close(outcome, 0, 0);
        }
    }
}

async fn cancelled(cancel: oneshot::Receiver<()>) {
    if cancel.await.is_err() {
        pending::<()>().await;
    }
}

async fn limited<T>(limit: Option<Duration>, work: impl Future<Output = T>) -> Result<T, BrokerError> {
    match limit {
        Some(limit) => timeout(limit, work).await.map_err(|_| BrokerError::TimedOut),
        None => Ok(work.await),
    }
}

fn cap(mut text: String, max: Option<usize>) -> (String, bool) {
    match max {
        Some(max) if text.len() > max => {
            text.truncate(text.floor_char_boundary(max));
            (text, true)
        }
        _ => (text, false),
    }
}

fn cut_lines(text: String, max: Option<usize>) -> (String, bool) {
    let Some(max) = max else {
        return (text, false);
    };
    if text.split_inclusive('\n').all(|line| line.len() <= max) {
        return (text, false);
    }
    let mut shaped = String::with_capacity(text.len());
    for line in text.split_inclusive('\n') {
        if line.len() <= max {
            shaped.push_str(line);
        } else {
            shaped.push_str(&line[..line.floor_char_boundary(max)]);
            shaped.push('\n');
        }
    }
    (shaped, true)
}

fn shape(text: String, output: &ToolOutput, cap_bytes: Option<usize>) -> (String, bool) {
    let (text, lines_cut) = cut_lines(text, output.line_limit);
    let limit = match (output.limit, cap_bytes) {
        (Some(limit), Some(cap_bytes)) => Some(limit.min(cap_bytes)),
        (limit, cap_bytes) => limit.or(cap_bytes),
    };
    let (text, cut) = cap(text, limit);
    (text, output.truncated || lines_cut || cut)
}

// A one-line command is shown exactly. The longer scripts that some read tools generate are described in words.
fn is_short_command(command: &str) -> bool {
    command.len() <= 200 && !command.contains('\n')
}

fn tool_error(error: ToolError) -> BrokerError {
    match error {
        ToolError::Withheld => BrokerError::Withheld,
        ToolError::Failed(reason) => BrokerError::Failed(reason),
    }
}

fn command_report(status: Option<u32>, error_output: &str, output: &str) -> String {
    let status = status.map_or_else(|| "unknown".to_string(), |status| status.to_string());
    let mut report = format!("exit status: {status}\n");
    if !error_output.is_empty() {
        report.push_str("error output:\n");
        report.push_str(error_output);
        if !error_output.ends_with('\n') {
            report.push('\n');
        }
    }
    report.push_str("output:\n");
    report.push_str(output);
    report
}

impl Broker {
    pub fn new(
        registry: Registry, policy: Policy, audit: Arc<dyn AuditSink>, consent: Arc<dyn Consent>,
        consent_timeout: Duration,
    ) -> Broker {
        Broker {
            registry,
            policy,
            audit,
            consent,
            consent_timeout,
            slots: Mutex::default(),
            grants: std::sync::RwLock::new(Grants(
                [(OWNER_ROLE.to_string(), Grant { mode: Mode::Allow, rules: CommandRules::default() })].into(),
            )),
            commands: Default::default(),
            connection_commands: Default::default(),
        }
    }

    pub fn set_command_rules(&self, rules: CommandRules) {
        *self.commands.write().unwrap_or_else(std::sync::PoisonError::into_inner) = rules;
    }

    pub fn set_connection_rules(&self, connection: &str, rules: CommandRules) {
        let mut all = self.connection_commands.write().unwrap_or_else(std::sync::PoisonError::into_inner);
        all.insert(connection.to_string(), rules);
    }

    fn rule(&self, connection: &str, command: &str) -> Ruling {
        let mut rules = self.commands.read().unwrap_or_else(std::sync::PoisonError::into_inner).clone();
        let all = self.connection_commands.read().unwrap_or_else(std::sync::PoisonError::into_inner);
        if let Some(extra) = all.get(connection) {
            rules.allow.extend(extra.allow.iter().cloned());
            rules.deny.extend(extra.deny.iter().cloned());
        }
        rules.judge(command)
    }

    // The role grants decide how loose a call may be; the desktop starts with the owner's role at Allow.
    pub fn set_grants(&self, grants: Grants) {
        *self.grants.write().unwrap_or_else(std::sync::PoisonError::into_inner) = grants;
    }

    fn mode_for(&self, subject: &Subject, requested: Option<Mode>) -> Option<Mode> {
        self.grants.read().unwrap_or_else(std::sync::PoisonError::into_inner).effective(subject, requested)
    }

    pub fn describe(&self, subject: &Subject, mode: Option<Mode>) -> Vec<ToolInfo> {
        self.registry.describe(subject, &self.policy, self.mode_for(subject, mode))
    }

    pub async fn run(&self, call: Call<'_>) -> Result<ToolResult, BrokerError> {
        self.run_with(call, self.consent.as_ref()).await
    }

    pub async fn run_with(&self, call: Call<'_>, consent: &dyn Consent) -> Result<ToolResult, BrokerError> {
        match call.subject.kind {
            SubjectKind::Agent | SubjectKind::ApiClient => self.run_for_agent(call, consent).await,
            SubjectKind::User | SubjectKind::System => self.run_for_owner(call).await,
        }
    }

    fn slot(&self, connection: &str) -> Arc<Semaphore> {
        let mut slots = self.slots.lock().unwrap_or_else(|poisoned| poisoned.into_inner());
        slots.entry(connection.to_string()).or_insert_with(|| Arc::new(Semaphore::new(CALLS_PER_CONNECTION))).clone()
    }

    fn decide(&self, call: &Call<'_>, tool: &dyn Tool) -> Decision {
        let mut operation = Operation::new(call.subject.clone(), tool.name(), call.connection, tool.risk());
        operation.tier = call.tier;
        self.policy.decide(&operation, self.mode_for(&call.subject, call.mode))
    }

    fn trail<'a>(&'a self, call: &Call<'a>) -> Trail<'a> {
        // shortcut: the audit log keeps only the kind and id, not on_behalf_of or device; extend it with the hash format.
        let actor = match call.subject.kind {
            SubjectKind::User => Actor::User,
            SubjectKind::System => Actor::System,
            SubjectKind::Agent => Actor::Agent(call.subject.id.clone()),
            SubjectKind::ApiClient => Actor::Agent(format!("api:{}", call.subject.id)),
        };
        Trail {
            audit: self.audit.as_ref(),
            actor,
            action: label(call.tool),
            connection: call.connection,
            environment: environment(call.tier),
            summary: summary(call.tool, &call.arguments, None),
            started: Instant::now(),
            requested: AtomicBool::new(false),
            sent: AtomicBool::new(false),
            finished: AtomicBool::new(false),
        }
    }

    // The owner is decided and audited like everyone else; the owner's own calls skip only consent, caution and redaction.
    async fn run_for_owner(&self, call: Call<'_>) -> Result<ToolResult, BrokerError> {
        let mut trail = self.trail(&call);
        let Some(tool) = self.registry.get(call.tool) else {
            return Err(trail.denied(BrokerError::UnknownTool));
        };
        if let Err(error) = tool.preview(&call.arguments) {
            let error = safe_error(error);
            trail.summary = summary(call.tool, &call.arguments, Some(&error));
            return Err(trail.denied(BrokerError::BadArguments(error)));
        }
        if let Decision::Deny(reason) = self.decide(&call, tool.as_ref()) {
            return Err(trail.denied(BrokerError::Denied(reason)));
        }
        let Some(runner) = call.runner else {
            return Err(trail.denied(BrokerError::Unsupported));
        };
        trail.request().map_err(|SinkError| BrokerError::AuditUnavailable)?;
        let context = ToolContext { runner, rules: call.rules, desk: call.desk };
        let result = tokio::select! {
            biased;
            () = cancelled(call.cancel) => return Err(trail.finish(Outcome::Cancelled, BrokerError::Cancelled)),
            result = limited(call.timeout, tool.call(&context, &call.arguments)) => result,
        };
        let mut output = match result.and_then(|output| output.map_err(tool_error)) {
            Ok(output) => output,
            Err(error) => return Err(trail.finish(Outcome::Failed, error)),
        };
        let (text, text_cut) = shape(std::mem::take(&mut output.text), &output, call.output_cap);
        let (stderr, stderr_cut) = cap(output.stderr, call.output_cap);
        trail.close(Outcome::Ok, text.len(), 0).map_err(|SinkError| BrokerError::AuditWriteFailed)?;
        Ok(ToolResult { text, truncated: text_cut || stderr_cut, redactions: 0, status: output.status, stderr })
    }

    async fn run_for_agent(&self, call: Call<'_>, consent: &dyn Consent) -> Result<ToolResult, BrokerError> {
        let mut trail = self.trail(&call);
        let Some(tool) = self.registry.get(call.tool) else {
            return Err(trail.denied(BrokerError::UnknownTool));
        };
        let command = match tool.preview(&call.arguments) {
            Ok(command) => command,
            Err(error) => {
                let error = safe_error(error);
                trail.summary = summary(call.tool, &call.arguments, Some(&error));
                return Err(trail.denied(BrokerError::BadArguments(error)));
            }
        };
        let mut decision = self.decide(&call, tool.as_ref());
        if let Decision::Deny(reason) = decision {
            return Err(trail.denied(BrokerError::Denied(reason)));
        }
        // A deny rule written as tool:<name> switches a whole tool off.
        if self.rule(call.connection, &format!("tool:{}", call.tool)) == Ruling::Denied {
            return Err(trail.denied(BrokerError::Denied(DenyReason::ToolDenied)));
        }
        let executes = tool.risk() == Risk::Execute;
        let ruling = if executes { self.rule(call.connection, &command) } else { Ruling::Unlisted };
        let nested = executes.then(|| tool.nested(&call.arguments)).flatten();
        if ruling == Ruling::Denied || nested.is_some_and(|inner| self.rule(call.connection, &inner) == Ruling::Denied)
        {
            return Err(trail.denied(BrokerError::Denied(DenyReason::CommandDenied)));
        }
        let caution = if executes { tool.caution(&call.arguments) } else { None };
        let elevated = executes && tool.elevated(&call.arguments);
        if caution.is_some() || elevated {
            decision = Decision::NeedsConsent;
        }
        let by_rule = (ruling == Ruling::Allowed || executes && is_read_only(&command))
            && caution.is_none()
            && self.mode_for(&call.subject, call.mode) == Some(Mode::Auto)
            && call.tier != Some(Tier::Prod);
        if by_rule {
            decision = Decision::Allow;
        }
        let rememberable = caution.is_none()
            && if executes {
                self.mode_for(&call.subject, call.mode) == Some(Mode::Auto) && call.tier != Some(Tier::Prod)
            } else {
                // Reads can be allowed for the rest of a chat, even on production; their results are still reviewed.
                tool.risk() == Risk::Read
            };
        let Some(runner) = call.runner else {
            return Err(trail.denied(BrokerError::Unsupported));
        };
        trail.request().map_err(|SinkError| BrokerError::AuditUnavailable)?;
        let cancel = cancelled(call.cancel);
        tokio::pin!(cancel);
        let mut approved = if by_rule { ApprovedBy::Rule } else { ApprovedBy::AllowMode };
        if decision == Decision::NeedsConsent {
            let context = ToolContext { runner, rules: call.rules, desk: call.desk };
            let described =
                timeout(DESCRIBE_TIMEOUT, tool.describe_change(&context, &call.arguments)).await.ok().flatten();
            let request = ConsentRequest {
                elevated,
                follow_up: tool.follow_up(&call.arguments),
                tool: tool.name().to_string(),
                connection: call.connection.to_string(),
                tier: call.tier.unwrap_or(Tier::Prod),
                arguments: redact_text(&call.arguments.to_string()).text,
                command: if let Some(change) = described {
                    change
                } else if executes || is_short_command(&command) {
                    command
                } else {
                    readable(call.tool, &call.arguments)
                },
                caution,
                rememberable,
            };
            let answer = tokio::select! {
                biased;
                () = &mut cancel => return Err(trail.finish(Outcome::Cancelled, BrokerError::Cancelled)),
                answer = timeout(self.consent_timeout, consent.ask(&request)) => answer,
            };
            approved = match answer.unwrap_or(ConsentAnswer::Declined) {
                ConsentAnswer::Approved => ApprovedBy::Owner,
                ConsentAnswer::Remembered if rememberable => ApprovedBy::Remembered,
                _ => return Err(trail.finish(Outcome::Declined, BrokerError::Declined)),
            };
        }
        if executes {
            trail.summary.push_str(approved.note());
        }
        if (executes || decision == Decision::NeedsConsent) && trail.write(Outcome::Approved, 0, 0).is_err() {
            return Err(trail.finish(Outcome::Failed, BrokerError::AuditUnavailable));
        }
        let context = ToolContext { runner, rules: call.rules, desk: call.desk };
        let slot = self.slot(call.connection);
        let requested = call.timeout.or(executes.then_some(self.policy.max_timeout));
        let work = async {
            let _permit = slot.acquire_owned().await;
            if executes {
                trail.sent.store(true, Ordering::SeqCst);
                consent.dispatching(approved);
            }
            limited(Some(self.policy.timeout_for(requested)), tool.call(&context, &call.arguments)).await
        };
        let unknown = |error| if trail.sent.load(Ordering::SeqCst) { BrokerError::OutcomeUnknown } else { error };
        let result = tokio::select! {
            biased;
            () = &mut cancel => return Err(trail.finish(Outcome::Cancelled, unknown(BrokerError::Cancelled))),
            result = work => result,
        };
        let output = match result.and_then(|output| output.map_err(tool_error)) {
            Ok(output) => output,
            Err(BrokerError::Withheld) => return Err(trail.finish(Outcome::Denied, BrokerError::Withheld)),
            Err(error) => return Err(trail.finish(Outcome::Failed, unknown(error))),
        };
        self.redact_and_record(&trail, output, executes)
    }

    fn redact_and_record(
        &self, trail: &Trail<'_>, mut output: ToolOutput, executes: bool,
    ) -> Result<ToolResult, BrokerError> {
        let withheld = || trail.finish(Outcome::Denied, BrokerError::Withheld);
        let Redaction::Clean(redacted) = redact_bytes(output.text.as_bytes()) else {
            return Err(withheld());
        };
        let mut redactions = redacted.total;
        let mut text = redacted.text;
        let mut status = None;
        if executes {
            let Redaction::Clean(error_output) = redact_bytes(output.stderr.as_bytes()) else {
                return Err(withheld());
            };
            redactions += error_output.total;
            status = output.status;
            let (error_output, error_cut) = cap(error_output.text, Some(ERROR_OUTPUT_BYTES));
            output.truncated |= error_cut;
            text = command_report(status, &error_output, &text);
        }
        let (text, truncated) = shape(text, &output, Some(self.policy.output_cap));
        trail.close(Outcome::Ok, text.len(), redactions).map_err(|SinkError| BrokerError::AuditWriteFailed)?;
        Ok(ToolResult { text, truncated, redactions, status, stderr: String::new() })
    }
}

#[cfg(test)]
mod tests;
