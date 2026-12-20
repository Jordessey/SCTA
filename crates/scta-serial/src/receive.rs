//! Frame diagnostic text independently of operating-system read boundaries.
use scta_core::Monitor;

const MAX_LINE: usize = 256;

pub(super) struct Lines<'a> {
    monitor: &'a Monitor,
    device: &'a str,
    bytes: Vec<u8>,
    truncated: bool,
}

impl<'a> Lines<'a> {
    pub fn new(monitor: &'a Monitor, device: &'a str) -> Self {
        Self {
            monitor,
            device,
            bytes: Vec::new(),
            truncated: false,
        }
    }

    pub fn pending(&self) -> bool {
        !self.bytes.is_empty()
    }

    pub fn feed(&mut self, chunk: &[u8]) {
        for &byte in chunk {
            match byte {
                b'\r' | b'\n' => self.flush(),
                _ if self.bytes.len() < MAX_LINE => self.bytes.push(byte),
                _ => self.truncated = true,
            }
        }
    }

    pub fn flush(&mut self) {
        if !self.pending() {
            return;
        }
        let mut text = String::new();
        for c in String::from_utf8_lossy(&self.bytes).chars() {
            if c.is_control() {
                text.extend(c.escape_debug());
            } else {
                text.push(c);
            }
        }
        if self.truncated {
            text.push_str(" … [truncated]");
        }
        self.monitor
            .push_received(format!("RX {}: {text}", self.device));
        self.bytes.clear();
        self.truncated = false;
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn framing_survives_split_reads_and_limits_unterminated_input() {
        let monitor = Monitor::default();
        let mut lines = Lines::new(&monitor, "Uno");
        lines.feed(b"HEL");
        lines.feed(b"LO\r");
        lines.feed(b"\nOK\nTEMP=\xc2");
        lines.feed(b"\xb0\rBAD=\xff\x00\n");
        lines.feed(&[b'x'; 4096]);
        assert_eq!(lines.bytes.len(), MAX_LINE);
        lines.flush();
        lines.feed(b"next");
        lines.flush();
        let mut history = monitor.recent();
        history.reverse();
        assert_eq!(
            &history[..4],
            [
                "RX Uno: HELLO",
                "RX Uno: OK",
                "RX Uno: TEMP=°",
                "RX Uno: BAD=�\\0"
            ]
        );
        assert!(history[4].ends_with("[truncated]"));
        assert_eq!(history[5], "RX Uno: next");
    }
}
