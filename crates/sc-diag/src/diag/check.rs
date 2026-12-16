use chrono::DateTime;

use super::types::{
    App, Attempt, BUNDLE_KIND, BUNDLE_VERSION, Bundle, ErrorEntry, EventsBody, MAX_ATTEMPTS,
    MAX_COMPONENT_STACK_CHARS, MAX_CONTEXT_KEYS, MAX_CONTEXT_VALUE_CHARS, MAX_ERROR_CHARS,
    MAX_ERRORS, MAX_EVENTS, MAX_LOG_LINE_CHARS, MAX_LOG_LINES, MAX_MESSAGE_CHARS,
    MAX_NETCHECK_CHARS, MAX_PATH_CHARS, MAX_SHORT_CHARS, MAX_STACK_CHARS,
};
use crate::diag_fingerprint::fingerprint;

const METHODS: [&str; 7] = ["GET", "HEAD", "POST", "PUT", "PATCH", "DELETE", "OPTIONS"];

const TRACE_PATTERN: &str = "^[0-9a-f]{32}$";
const SPAN_PATTERN: &str = "^[0-9a-f]{16}$";
const FINGERPRINT_PATTERN: &str = "^[0-9a-f]{16}$";
const INSTALL_PATTERN: &str = "^[0-9a-f]{12}$";

impl ErrorEntry {
    pub fn recompute_fingerprint(&mut self) {
        self.fingerprint = fingerprint(
            self.kind,
            &self.message,
            self.stack.as_deref(),
            &self.context,
        );
    }

    pub fn check(&self) -> Result<(), String> {
        timestamp("error.at", &self.at)?;
        chars("error.message", &self.message, MAX_MESSAGE_CHARS)?;
        if let Some(stack) = &self.stack {
            chars("error.stack", stack, MAX_STACK_CHARS)?;
        }
        if let Some(stack) = &self.component_stack {
            chars("error.component_stack", stack, MAX_COMPONENT_STACK_CHARS)?;
        }
        if let Some(trace) = &self.trace {
            hex("error.trace", trace, TRACE_PATTERN)?;
        }
        hex("error.fingerprint", &self.fingerprint, FINGERPRINT_PATTERN)?;
        if self.context.len() > MAX_CONTEXT_KEYS {
            return Err("error.context has too many keys".to_owned());
        }
        for (key, value) in &self.context {
            chars("error.context key", key, MAX_SHORT_CHARS)?;
            chars("error.context value", value, MAX_CONTEXT_VALUE_CHARS)?;
        }
        Ok(())
    }
}

impl Bundle {
    pub fn check(&self) -> Result<(), String> {
        if self.kind != BUNDLE_KIND || self.v != BUNDLE_VERSION {
            return Err("unknown bundle kind or version".to_owned());
        }
        timestamp("at", &self.at)?;
        self.app.check()?;
        chars("quality", &self.session.quality, MAX_SHORT_CHARS)?;
        if self.session.route.len() > 4 {
            return Err("route has too many keys".to_owned());
        }
        for (key, value) in &self.session.route {
            chars("route key", key, MAX_SHORT_CHARS)?;
            chars("route value", value, MAX_SHORT_CHARS)?;
        }
        if self.attempts.len() > MAX_ATTEMPTS {
            return Err("too many attempts".to_owned());
        }
        for attempt in &self.attempts {
            attempt.check()?;
        }
        if self.errors.len() > MAX_ERRORS {
            return Err("too many errors".to_owned());
        }
        for entry in &self.errors {
            entry.check()?;
        }
        if let Some(index) = self.trigger.error
            && index as usize >= self.errors.len()
        {
            return Err("trigger.error points past errors".to_owned());
        }
        if let Some(netcheck) = &self.netcheck {
            chars("netcheck", netcheck, MAX_NETCHECK_CHARS)?;
        }
        if self.log_tail.len() > MAX_LOG_LINES {
            return Err("log_tail is too long".to_owned());
        }
        for line in &self.log_tail {
            chars("log_tail line", line, MAX_LOG_LINE_CHARS)?;
        }
        Ok(())
    }
}

impl EventsBody {
    pub fn check(&self) -> Result<(), String> {
        self.app.check()?;
        if self.events.is_empty() || self.events.len() > MAX_EVENTS {
            return Err("events must hold 1 to 50 entries".to_owned());
        }
        for entry in &self.events {
            entry.check()?;
        }
        Ok(())
    }
}

impl App {
    pub fn check(&self) -> Result<(), String> {
        for (name, value) in [
            ("version", &self.version),
            ("os", &self.os),
            ("os_version", &self.os_version),
            ("arch", &self.arch),
            ("install", &self.install),
            ("locale", &self.locale),
        ] {
            chars(name, value, MAX_SHORT_CHARS)?;
        }
        hex("app.id", &self.id, INSTALL_PATTERN)
    }
}

impl Attempt {
    fn check(&self) -> Result<(), String> {
        timestamp("attempt.at", &self.at)?;
        hex("attempt.trace", &self.trace, TRACE_PATTERN)?;
        hex("attempt.span", &self.span, SPAN_PATTERN)?;
        if !METHODS.contains(&self.method.as_str()) {
            return Err("attempt.method is not an HTTP method".to_owned());
        }
        chars("attempt.path", &self.path, MAX_PATH_CHARS)?;
        hop(&self.hop)?;
        if let Some(error) = &self.error {
            chars("attempt.error", error, MAX_ERROR_CHARS)?;
        }
        Ok(())
    }
}

fn timestamp(name: &str, value: &str) -> Result<(), String> {
    chars(name, value, MAX_SHORT_CHARS)?;
    DateTime::parse_from_rfc3339(value)
        .map(|_| ())
        .map_err(|_| format!("{name} must be an RFC 3339 timestamp"))
}

fn hop(value: &str) -> Result<(), String> {
    let numbered = value.strip_prefix(['r', 'p']).is_some_and(|digits| {
        !digits.is_empty() && digits.bytes().all(|byte| byte.is_ascii_digit())
    });
    if !matches!(value, "direct" | "relay" | "pro") && !numbered {
        return Err("attempt.hop must be direct, relay, pro, rN or pN".to_owned());
    }
    Ok(())
}

fn chars(name: &str, value: &str, max: usize) -> Result<(), String> {
    if value.chars().count() > max {
        return Err(format!("{name} is longer than {max} characters"));
    }
    Ok(())
}

fn hex(name: &str, value: &str, pattern: &str) -> Result<(), String> {
    let length = match pattern {
        TRACE_PATTERN => 32,
        INSTALL_PATTERN => 12,
        _ => 16,
    };
    let lower_hex = value
        .bytes()
        .all(|byte| byte.is_ascii_digit() || (b'a'..=b'f').contains(&byte));
    if value.len() != length || !lower_hex {
        return Err(format!("{name} must be {length} lowercase hex characters"));
    }
    Ok(())
}
