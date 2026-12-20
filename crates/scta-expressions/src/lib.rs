//! Compiled, locale-independent serial templates.
use anyhow::{Result, anyhow, bail, ensure};
use scta_core::{Snapshot, Value};
use std::fmt::Write;

#[derive(Clone, Debug)]
pub struct Template(Vec<Part>);

#[derive(Clone, Debug)]
enum Part {
    Literal(String),
    Field {
        path: String,
        precision: Option<usize>,
        fallback: Option<String>,
    },
}

// Protobuf field identifiers, optionally followed by one repeated-field index.
fn valid_path(path: &str) -> bool {
    path.split('.').all(|segment| {
        let name = if let Some((name, suffix)) = segment.split_once('[') {
            let Some(index) = suffix.strip_suffix(']') else {
                return false;
            };
            if index.is_empty() || !index.bytes().all(|c| c.is_ascii_digit()) {
                return false;
            }
            name
        } else {
            segment
        };
        let mut chars = name.bytes();
        chars
            .next()
            .is_some_and(|c| c.is_ascii_alphabetic() || c == b'_')
            && chars.all(|c| c.is_ascii_alphanumeric() || c == b'_')
    })
}

impl Template {
    pub fn parse(input: &str) -> Result<Self> {
        ensure!(input.len() <= 4096, "Template exceeds 4096 bytes");
        let mut parts = Vec::new();
        let mut literal = String::new();
        let mut chars = input.char_indices().peekable();
        while let Some((offset, ch)) = chars.next() {
            match ch {
                '\\' => literal.push(match chars.next().map(|(_, c)| c) {
                    Some('n') => '\n',
                    Some('r') => '\r',
                    Some('t') => '\t',
                    Some('\\') => '\\',
                    _ => bail!("Invalid escape at byte {offset}"),
                }),
                '{' | '}' if chars.next_if(|(_, c)| *c == ch).is_some() => literal.push(ch),
                '}' => bail!("Unmatched closing brace at byte {offset}"),
                '{' => {
                    if !literal.is_empty() {
                        parts.push(Part::Literal(std::mem::take(&mut literal)));
                    }
                    let end = chars
                        .by_ref()
                        .find(|(_, c)| *c == '}')
                        .ok_or_else(|| anyhow!("Unclosed field at byte {offset}"))?
                        .0;
                    let field = &input[offset + 1..end];
                    let (spec, fallback) = field
                        .split_once('|')
                        .map_or((field, None), |(s, f)| (s, Some(f.to_owned())));
                    let (path, format) = spec
                        .split_once(':')
                        .map_or((spec, None), |(p, f)| (p, Some(f)));
                    ensure!(valid_path(path), "Invalid property path at byte {offset}");
                    let precision = match format {
                        None => None,
                        Some("0") => Some(0),
                        Some(f) => {
                            let digits = f
                                .strip_prefix("0.")
                                .filter(|s| {
                                    (1..=9).contains(&s.len()) && s.bytes().all(|c| c == b'0')
                                })
                                .ok_or_else(|| {
                                    anyhow!("Use 0 or 0.0 through 0.000000000 at byte {offset}")
                                })?;
                            Some(digits.len())
                        }
                    };
                    parts.push(Part::Field {
                        path: path.into(),
                        precision,
                        fallback,
                    });
                }
                c => literal.push(c),
            }
        }
        if !literal.is_empty() {
            parts.push(Part::Literal(literal));
        }
        Ok(Self(parts))
    }

    /// Unusable property values render as `null` unless given an explicit fallback.
    pub fn render(&self, frame: &Snapshot) -> Result<String> {
        let mut out = String::new();
        let fresh = frame.fresh();
        for part in &self.0 {
            match part {
                Part::Literal(s) => out.push_str(s),
                Part::Field {
                    path,
                    precision,
                    fallback,
                } => {
                    let value = frame
                        .fields
                        .get(path)
                        .filter(|_| fresh)
                        .map(|p| &p.value)
                        .filter(|v| !matches!(v, Value::Float(n) if !n.is_finite()));
                    match (value, precision) {
                        (Some(v), None) => write!(out, "{v}")?,
                        (Some(Value::Float(v)), Some(p)) => write!(out, "{v:.p$}")?,
                        (Some(v @ (Value::Signed(_) | Value::Unsigned(_))), Some(p)) => {
                            write!(out, "{v}")?;
                            if *p > 0 {
                                out.push('.');
                                for _ in 0..*p {
                                    out.push('0');
                                }
                            }
                        }
                        _ => out.push_str(fallback.as_deref().unwrap_or("null")),
                    }
                }
            }
            ensure!(out.len() <= 65536, "Rendered message exceeds 64 KiB");
        }
        Ok(out)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use scta_core::{Property, STALE_AFTER, State};
    use std::time::Instant;
    #[test]
    fn exact_bytes_types_precision_and_fallback() {
        let mut s = Snapshot::status(State::Streaming);
        s.received = Some(Instant::now());
        for (name, value) in [
            ("v", Value::Float(12.375)),
            ("enabled", Value::Bool(false)),
            ("big", Value::Unsigned(u64::MAX)),
            ("zero", Value::Signed(0)),
            ("name", Value::Text("pilot".into())),
            ("mode", Value::Enum("ON".into())),
        ] {
            s.fields.insert(
                name.into(),
                Property {
                    kind: "test",
                    value,
                },
            );
        }
        let t = Template::parse(
            r"{{{v:0.00}}},{enabled},{big:0.0},{zero},{name}/{mode},{missing|NA}\r\n\\",
        )
        .unwrap();
        assert_eq!(
            t.render(&s).unwrap(),
            "{12.38},false,18446744073709551615.0,0,pilot/ON,NA\r\n\\"
        );
        let t = Template::parse(r"V={v:0.0};M={missing};I={enabled:0};F={enabled:0|NA}\n").unwrap();
        assert_eq!(t.render(&s).unwrap(), "V=12.4;M=null;I=null;F=NA\n");
        s.received = Some(Instant::now() - STALE_AFTER);
        assert_eq!(t.render(&s).unwrap(), "V=null;M=null;I=null;F=NA\n");
        s.received = Some(Instant::now());
        assert_eq!(t.render(&s).unwrap(), "V=12.4;M=null;I=null;F=NA\n");
    }
    #[test]
    fn non_finite_numbers_use_null_or_explicit_fallback() {
        let t = Template::parse("{v},{v:0.0},{v|NA},{v|}").unwrap();
        let mut s = Snapshot::status(State::Streaming);
        s.received = Some(Instant::now());
        for v in [f64::NAN, f64::INFINITY, f64::NEG_INFINITY] {
            s.fields.insert(
                "v".into(),
                Property {
                    kind: "double",
                    value: Value::Float(v),
                },
            );
            assert_eq!(t.render(&s).unwrap(), "null,null,NA,");
        }
    }
    #[test]
    fn rejects_malformed_templates() {
        for input in [
            "{",
            "}",
            "{}",
            "{x:f}",
            "{x:0.}",
            "\\q",
            "\\",
            "{bad path}",
            "{a..b}",
            "{a[bad]}",
            "{a[0}",
            "{1field}",
        ] {
            assert!(Template::parse(input).is_err(), "{input}");
        }
    }
}
