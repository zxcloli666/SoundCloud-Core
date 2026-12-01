use std::cell::Cell;
use std::rc::Rc;
use std::sync::Arc;
use std::time::{Duration, Instant};

use mlua::{HookTriggers, Lua, LuaOptions, LuaSerdeExt, StdLib, Table, Value, VmState};
use serde::de::DeserializeOwned;

use crate::card::Card;
use crate::fetch::{Fetch, Request};
use crate::guard::{Denied, Guard};

const HOOK_EVERY: u32 = 50_000;
const UNSAFE_GLOBALS: [&str; 15] = [
    "load",
    "loadstring",
    "loadfile",
    "dofile",
    "require",
    "collectgarbage",
    "getmetatable",
    "setmetatable",
    "rawget",
    "rawset",
    "rawequal",
    "rawlen",
    "newproxy",
    "_G",
    "package",
];

#[derive(Clone, Copy)]
pub struct Limits {
    pub max_calls: u32,
    pub max_time: Duration,
    pub max_memory: usize,
}

impl Default for Limits {
    fn default() -> Self {
        Self {
            max_calls: 24,
            max_time: Duration::from_secs(45),
            max_memory: 32 * 1024 * 1024,
        }
    }
}

#[derive(Debug, PartialEq, Eq, thiserror::Error)]
pub enum RunError {
    #[error("denied: {}", .0.code())]
    Denied(Denied),
    #[error("script: {0}")]
    Script(String),
    #[error("sandbox: {0}")]
    Sandbox(String),
}

impl RunError {
    pub fn code(&self) -> &'static str {
        match self {
            RunError::Denied(denied) => denied.code(),
            RunError::Script(_) => "script",
            RunError::Sandbox(_) => "sandbox",
        }
    }
}

pub struct Inputs<'a> {
    pub action: &'a str,
    pub params: &'a serde_json::Value,
    pub language: &'a str,
    pub tz_offset: i32,
    pub card: Option<&'a Card>,
    pub url: Option<&'a str>,
}

pub struct Job<'a> {
    pub script: &'a str,
    pub inputs: Inputs<'a>,
    pub hosts: &'a [String],
    pub fetch: Arc<dyn Fetch>,
    pub limits: Limits,
}

pub fn run<T: DeserializeOwned>(job: Job<'_>) -> Result<T, RunError> {
    let deadline = Instant::now() + job.limits.max_time;
    let denied = Rc::new(Cell::new(None));
    let lua = vm(job.limits.max_memory, deadline).map_err(sandbox)?;
    register(&lua, &job, deadline, &denied).map_err(sandbox)?;
    set_inputs(&lua, &job.inputs).map_err(sandbox)?;
    let ran = lua
        .load(job.script)
        .set_name("pay-bundle")
        .eval::<Value>()
        .and_then(|value| lua.from_value::<T>(value));
    scrub(&lua);
    match (denied.get(), ran) {
        (Some(reason), _) => Err(RunError::Denied(reason)),
        (None, Ok(value)) => Ok(value),
        (None, Err(error)) => Err(RunError::Script(first_line(&error.to_string()))),
    }
}

fn vm(max_memory: usize, deadline: Instant) -> mlua::Result<Lua> {
    let lua = Lua::new_with(
        StdLib::STRING | StdLib::TABLE | StdLib::MATH,
        LuaOptions::default(),
    )?;
    lua.set_memory_limit(max_memory)?;
    for name in UNSAFE_GLOBALS {
        lua.globals().set(name, Value::Nil)?;
    }
    lua.globals()
        .get::<Table>("string")?
        .set("dump", Value::Nil)?;
    lua.set_hook(
        HookTriggers::new().every_nth_instruction(HOOK_EVERY),
        move |_, _| match Instant::now() >= deadline {
            true => Err(mlua::Error::RuntimeError("deadline".into())),
            false => Ok(VmState::Continue),
        },
    );
    Ok(lua)
}

fn register(
    lua: &Lua,
    job: &Job<'_>,
    deadline: Instant,
    denied: &Rc<Cell<Option<Denied>>>,
) -> mlua::Result<()> {
    let globals = lua.globals();
    globals.set("log", lua.create_function(|_, _: mlua::MultiValue| Ok(()))?)?;
    globals.set("json_encode", lua.create_function(json_encode)?)?;
    globals.set("json_decode", lua.create_function(json_decode)?)?;
    globals.set("urlencode", lua.create_function(urlencode)?)?;
    globals.set("b64encode", lua.create_function(b64encode)?)?;
    globals.set("jwe_encrypt", lua.create_function(jwe_encrypt)?)?;

    let guard = Guard::new(job.hosts, job.limits.max_calls);
    let fetch = job.fetch.clone();
    let denied = denied.clone();
    let http = lua.create_function(move |lua, table: Table| {
        if Instant::now() >= deadline {
            return Err(mlua::Error::RuntimeError("deadline".into()));
        }
        let request = read_request(&table)?;
        if let Err(reason) = guard.check(&request) {
            denied.set(Some(reason));
            return Err(mlua::Error::RuntimeError(reason.code().into()));
        }
        let response = fetch.call(request);
        let reply = lua.create_table()?;
        reply.set("status", response.status)?;
        reply.set("body", lua.create_string(&response.body)?)?;
        reply.set("headers", lua.create_table()?)?;
        if let Some(error) = response.error {
            reply.set("error", error)?;
        }
        Ok(reply)
    })?;
    globals.set("http", http)
}

fn read_request(table: &Table) -> mlua::Result<Request> {
    let mut headers = Vec::new();
    if let Some(given) = table.get::<Option<Table>>("headers")? {
        for pair in given.pairs::<String, String>() {
            headers.push(pair?);
        }
    }
    Ok(Request {
        url: table.get("url")?,
        method: table
            .get::<Option<String>>("method")?
            .unwrap_or_else(|| "GET".into()),
        headers,
        body: table
            .get::<Option<mlua::String>>("body")?
            .map(|body| body.as_bytes().to_vec())
            .unwrap_or_default(),
    })
}

fn set_inputs(lua: &Lua, inputs: &Inputs<'_>) -> mlua::Result<()> {
    let table = lua.create_table()?;
    table.set("action", inputs.action)?;
    table.set("params", lua.to_value(inputs.params)?)?;
    let env = lua.create_table()?;
    env.set("language", inputs.language)?;
    env.set("tz_offset", inputs.tz_offset)?;
    table.set("env", env)?;
    if let Some(card) = inputs.card {
        let fields = lua.create_table()?;
        fields.set("number", lua.create_string(&card.number)?)?;
        fields.set("expiry", lua.create_string(&card.expiry)?)?;
        fields.set("cvv", lua.create_string(&card.cvv)?)?;
        table.set("card", fields)?;
    }
    if let Some(url) = inputs.url {
        table.set("url", url)?;
    }
    lua.globals().set("inputs", table)
}

fn scrub(lua: &Lua) {
    let _ = lua.globals().set("inputs", Value::Nil);
    let _ = lua.gc_collect();
    let _ = lua.gc_collect();
}

fn json_encode(lua: &Lua, value: Value) -> mlua::Result<mlua::String> {
    let json: serde_json::Value = lua.from_value(value)?;
    let bytes = serde_json::to_vec(&json)
        .map_err(|e| mlua::Error::RuntimeError(format!("json_encode: {e}")))?;
    lua.create_string(bytes)
}

fn json_decode(lua: &Lua, text: mlua::String) -> mlua::Result<Value> {
    let json: serde_json::Value = serde_json::from_slice(&text.as_bytes())
        .map_err(|e| mlua::Error::RuntimeError(format!("json_decode: {e}")))?;
    lua.to_value(&json)
}

fn urlencode(lua: &Lua, text: mlua::String) -> mlua::Result<mlua::String> {
    const HEX: &[u8; 16] = b"0123456789ABCDEF";
    let mut out = String::new();
    for &byte in text.as_bytes().iter() {
        match byte {
            b'A'..=b'Z' | b'a'..=b'z' | b'0'..=b'9' | b'-' | b'_' | b'.' | b'~' => {
                out.push(byte as char)
            }
            _ => {
                out.push('%');
                out.push(HEX[(byte >> 4) as usize] as char);
                out.push(HEX[(byte & 0x0f) as usize] as char);
            }
        }
    }
    lua.create_string(out)
}

fn b64encode(lua: &Lua, text: mlua::String) -> mlua::Result<mlua::String> {
    use base64::Engine;
    lua.create_string(base64::engine::general_purpose::STANDARD.encode(text.as_bytes()))
}

fn jwe_encrypt(lua: &Lua, (key, text): (Value, mlua::String)) -> mlua::Result<mlua::String> {
    let key: serde_json::Value = lua.from_value(key)?;
    let compact = crate::jwe::encrypt(&key, &text.as_bytes())
        .map_err(|e| mlua::Error::RuntimeError(format!("jwe_encrypt: {e}")))?;
    lua.create_string(compact)
}

fn first_line(text: &str) -> String {
    text.lines()
        .next()
        .unwrap_or("")
        .chars()
        .take(160)
        .collect()
}

fn sandbox(error: mlua::Error) -> RunError {
    RunError::Sandbox(first_line(&error.to_string()))
}

#[cfg(test)]
#[path = "sandbox_tests.rs"]
mod tests;
