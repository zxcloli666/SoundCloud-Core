use schemars::{JsonSchema, generate::SchemaSettings};
use serde_json::{Value, json};

use super::types::{Bundle, CONTRACT_VERSION, EventsBody, MAX_BUNDLE_BYTES};

pub fn render_diag_contract() -> String {
    let mut rendered =
        serde_json::to_string_pretty(&diag_contract()).expect("the diag contract serializes");
    rendered.push('\n');
    rendered
}

pub fn diag_contract() -> Value {
    json!({
        "version": CONTRACT_VERSION,
        "max_bundle_bytes": MAX_BUNDLE_BYTES,
        "bundle": root_schema::<Bundle>("scd-diagnostics bundle"),
        "events": root_schema::<EventsBody>("scd-diagnostics events"),
        "report": root_schema::<crate::diag_report::Report>("scd-diagnostics report"),
        "issues": root_schema::<Vec<crate::diag_report::Issue>>("scd-diagnostics issues"),
        "issue": root_schema::<crate::diag_report::IssueDetail>("scd-diagnostics issue"),
    })
}

fn root_schema<T: JsonSchema>(title: &str) -> Value {
    let mut schema = SchemaSettings::draft2020_12()
        .into_generator()
        .into_root_schema_for::<T>();
    schema.insert("title".to_owned(), Value::from(title));
    Value::from(schema)
}
