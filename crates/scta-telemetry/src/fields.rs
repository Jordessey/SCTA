use crate::api::TelemetryStreamResponse;
use anyhow::{Context, Result};
use prost_reflect::{
    DescriptorPool, DynamicMessage, Kind, MessageDescriptor, ReflectMessage, Value as Wire,
};
use scta_core::{Property, Value};
use std::collections::BTreeMap;

pub(super) const SCHEMA: &[u8] = tonic::include_file_descriptor_set!("sc");

pub(super) fn descriptor() -> Result<MessageDescriptor> {
    DescriptorPool::decode(SCHEMA)?
        .get_message_by_name("sc.game.telemetry.v1.TelemetryStreamResponse")
        .context("Missing telemetry descriptor")
}

pub(super) fn discover(
    frame: &TelemetryStreamResponse,
    desc: &MessageDescriptor,
) -> Result<BTreeMap<String, Property>> {
    let mut dynamic = DynamicMessage::new(desc.clone());
    dynamic.transcode_from(frame)?;
    let mut fields = BTreeMap::new();
    visit_message("", &dynamic, &mut fields);
    Ok(fields)
}

fn visit_message(prefix: &str, message: &DynamicMessage, out: &mut BTreeMap<String, Property>) {
    for field in message.descriptor().fields() {
        if field.supports_presence() && !message.has_field(&field) {
            continue;
        }
        let path = if prefix.is_empty() {
            field.name().into()
        } else {
            format!("{prefix}.{}", field.name())
        };
        visit_value(path, &message.get_field(&field), &field.kind(), out);
    }
}

fn visit_value(path: String, value: &Wire, kind: &Kind, out: &mut BTreeMap<String, Property>) {
    let (kind, value) = match value {
        Wire::Message(m) => {
            visit_message(&path, m, out);
            return;
        }
        Wire::List(items) => {
            for (i, v) in items.iter().enumerate() {
                visit_value(format!("{path}[{i}]"), v, kind, out);
            }
            return;
        }
        Wire::Bool(v) => ("bool", Value::Bool(*v)),
        Wire::String(v) => ("string", Value::Text(v.clone())),
        Wire::I32(v) => ("int32", Value::Signed((*v).into())),
        Wire::I64(v) => ("int64", Value::Signed(*v)),
        Wire::U32(v) => ("uint32", Value::Unsigned((*v).into())),
        Wire::U64(v) => ("uint64", Value::Unsigned(*v)),
        Wire::F32(v) => ("float", Value::Float((*v).into())),
        Wire::F64(v) => ("double", Value::Float(*v)),
        Wire::EnumNumber(n) => {
            let name = match kind {
                Kind::Enum(e) => e.get_value(*n).map(|v| v.name().to_owned()),
                _ => None,
            };
            ("enum", Value::Enum(name.unwrap_or_else(|| n.to_string())))
        }
        // Neither bytes nor maps occurs in the pinned telemetry response schema.
        Wire::Bytes(_) | Wire::Map(_) => return,
    };
    out.insert(path, Property { kind, value });
}
