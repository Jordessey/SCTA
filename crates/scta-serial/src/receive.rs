//! Frame diagnostic text independently of operating-system read boundaries.
use scta_core::Monitor;

const MAX_LINE: usize = 256;

pub(super) struct Lines<'a> {
    monitor: &'a Monitor,
    device: &'a str,
    bytes: Vec<u8>,
    truncated: bool,
    partial: bool,
}

impl<'a> Lines<'a> {
    pub fn new(monitor: &'a Monitor, device: &'a str) -> Self {
        Self {
            monitor,
            device,
            bytes: Vec::new(),
            truncated: false,
            partial: false,
        }
    }

    pub fn pending(&self) -> bool {
        !self.bytes.is_empty()
    }

    pub fn feed(&mut self, chunk: &[u8], mut command_line: impl FnMut(&str)) {
        for &byte in chunk {
            match byte {
                b'\r' | b'\n' => {
                    if self.pending()
                        && !self.truncated
                        && !self.partial
                        && let Ok(line) = std::str::from_utf8(&self.bytes)
                    {
                        command_line(line);
                    }
                    self.flush();
                    self.partial = false;
                }
                _ if self.bytes.len() < MAX_LINE => self.bytes.push(byte),
                _ => self.truncated = true,
            }
        }
    }

    pub fn flush_partial(&mut self) {
        if self.pending() {
            self.partial = true;
            self.flush();
        }
    }

    fn flush(&mut self) {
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
        let mut complete = Vec::new();
        let mut record = |line: &str| complete.push(line.to_owned());
        lines.feed(b"HEL", &mut record);
        lines.feed(b"LO\r", &mut record);
        lines.feed(b"\nOK\nTEMP=\xc2", &mut record);
        lines.feed(b"\xb0\rBAD=\xff\x00\n", &mut record);
        lines.feed(&[b'x'; 4096], &mut record);
        assert_eq!(lines.bytes.len(), MAX_LINE);
        lines.flush_partial();
        lines.feed(b"next\n", &mut record);
        lines.feed(b"end", &mut record);
        lines.flush_partial();
        assert_eq!(complete, ["HELLO", "OK", "TEMP=°"]);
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
