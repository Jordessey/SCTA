//! Dispatch complete serial action commands independently of telemetry transmission.
use anyhow::{Context, Result, ensure};
use scta_core::Monitor;
use scta_telemetry::{GameActions, MAX_HOLD_MS};
use tokio::task::JoinSet;

fn parse(line: &str) -> Result<Option<(&str, Option<u32>)>> {
    let Some(arguments) = line.strip_prefix("ACTION ") else {
        return Ok(None);
    };
    let mut words = arguments.split_ascii_whitespace();
    let name = words.next().context("Expected ACTION <id> [hold_ms]")?;
    let hold_ms = words
        .next()
        .map(str::parse::<u32>)
        .transpose()
        .context("Hold must be a whole number of milliseconds")?;
    ensure!(words.next().is_none(), "Expected ACTION <id> [hold_ms]");
    ensure!(
        hold_ms.is_none_or(|ms| ms <= MAX_HOLD_MS),
        "Hold exceeds {MAX_HOLD_MS} ms"
    );
    Ok(Some((name, hold_ms)))
}

pub(super) fn dispatch(
    line: &str,
    game: Option<&GameActions>,
    monitor: &Monitor,
    pending: &mut JoinSet<()>,
) {
    let (name, hold_ms) = match parse(line) {
        Ok(Some(command)) => command,
        Ok(None) => return,
        Err(error) => {
            monitor.push(format!("Invalid action command: {error}"));
            return;
        }
    };
    let Some(game) = game else {
        monitor.push(format!("Action {name}: live game actions are unavailable"));
        return;
    };
    let _ = pending.try_join_next();
    if !pending.is_empty() {
        monitor.push(format!("Action {name}: previous action is still pending"));
        return;
    }
    let request = game.trigger(name, hold_ms);
    let name = name.to_owned();
    let monitor = monitor.clone();
    pending.spawn(async move {
        match request.await {
            Ok(()) => monitor.push(format!("Action {name}: OK")),
            Err(error) => monitor.push(format!("Action {name}: {error:#}")),
        }
    });
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn recognizes_only_action_commands_with_a_valid_duration() {
        assert_eq!(parse("READY").unwrap(), None);
        assert_eq!(
            parse("ACTION v_invoke_ping").unwrap(),
            Some(("v_invoke_ping", None))
        );
        assert_eq!(
            parse("ACTION v_invoke_ping 500").unwrap(),
            Some(("v_invoke_ping", Some(500)))
        );
        for malformed in [
            "ACTION ",
            "ACTION ping -1",
            "ACTION ping 10001",
            "ACTION ping 10 extra",
        ] {
            assert!(parse(malformed).is_err(), "{malformed}");
        }
    }
}
