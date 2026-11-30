use std::collections::BTreeMap;
use std::ops::Bound;

use serde_json::Value;

use crate::error::Error;

type StepFn = Box<dyn Fn(Value) -> Result<Value, String> + Send + Sync>;

pub struct Migrations {
    version: u32,
    steps: BTreeMap<u32, StepFn>,
}

impl Migrations {
    pub fn new(version: u32) -> Self {
        Self {
            version,
            steps: BTreeMap::new(),
        }
    }

    pub fn step<F>(mut self, to: u32, apply: F) -> Self
    where
        F: Fn(Value) -> Result<Value, String> + Send + Sync + 'static,
    {
        assert!(
            to > 0 && to <= self.version,
            "migration target v{to} out of range 1..={}",
            self.version
        );
        let prev = self.steps.insert(to, Box::new(apply));
        assert!(prev.is_none(), "duplicate migration for v{to}");
        self
    }

    pub fn version(&self) -> u32 {
        self.version
    }

    pub fn apply(&self, from: u32, mut value: Value) -> Result<(Value, bool), Error> {
        if from > self.version {
            return Err(Error::UnsupportedVersion {
                found: from,
                supported: self.version,
            });
        }
        if from == self.version {
            return Ok((value, false));
        }
        let mut current = from;
        for (&to, step) in self
            .steps
            .range((Bound::Excluded(from), Bound::Included(self.version)))
        {
            value = step(value).map_err(|message| Error::Migration {
                from: current,
                to,
                message,
            })?;
            current = to;
        }
        Ok((value, true))
    }
}

impl Default for Migrations {
    fn default() -> Self {
        Self::new(1)
    }
}
