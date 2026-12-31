//! Incremental command-line output. The host owns rendering, flushing and the final ending.
use std::io::{self, Write};

use ait_core::{Outcome, exit_code};
use serde::Serialize;

use crate::call::Call;
use crate::settled::Settled;

impl Call {
    /// Runs a producer with a sink for records. Each record is flushed immediately, as text or
    /// one JSON line. Only the latest record need be retained by the producer. The producer
    /// checks `cancelled` between bounded steps; cancellation determines the final ending.
    /// Output failures are returned to the producer and select the host's client-failure ending.
    pub fn stream<T: Serialize, G: Serialize, R: Serialize>(
        &self,
        text: impl Fn(&Outcome<T, G, R>) -> String,
        producer: impl FnOnce(&mut dyn FnMut(&Outcome<T, G, R>) -> io::Result<()>) -> Outcome<T, G, R>,
    ) -> Settled {
        let stdout = io::stdout();
        let mut writer = stdout.lock();
        let mut failed = false;
        let outcome = producer(&mut |record| {
            let result = render(&mut writer, self.json, record, &text);
            failed |= result.is_err();
            result
        });
        let kind = if self.cancelled().is_cancelled() {
            ait_core::OutcomeKind::Cancelled
        } else {
            outcome.kind()
        };
        Settled {
            output: String::new(),
            diagnostic: if failed {
                "could not write stream output".to_owned()
            } else {
                String::new()
            },
            exit: if failed {
                ait_core::CLIENT_FAILURE_EXIT
            } else {
                exit_code(kind)
            },
            kind,
        }
    }
}

fn render<T: Serialize, G: Serialize, R: Serialize>(
    writer: &mut dyn Write,
    json: bool,
    record: &Outcome<T, G, R>,
    text: &impl Fn(&Outcome<T, G, R>) -> String,
) -> io::Result<()> {
    if json {
        serde_json::to_writer(&mut *writer, record)?;
        writer.write_all(b"\n")?;
    } else {
        let rendered = text(record);
        writer.write_all(rendered.as_bytes())?;
        if !rendered.ends_with('\n') {
            writer.write_all(b"\n")?;
        }
    }
    writer.flush()
}

#[cfg(test)]
mod tests {
    use super::render;
    use ait_core::Outcome;

    #[test]
    fn records_are_separate_json_lines_or_rendered_text() {
        let record: Outcome<u32, (), ()> = Outcome::Cancelled {};
        let mut bytes = Vec::new();
        for _ in 0..2 {
            render(&mut bytes, true, &record, &|_| "stopped".to_owned()).expect("render");
        }
        assert_eq!(
            bytes,
            b"{\"kind\":\"cancelled\"}\n{\"kind\":\"cancelled\"}\n"
        );
        bytes.clear();
        render(&mut bytes, false, &record, &|_| "stopped".to_owned()).expect("render");
        assert_eq!(bytes, b"stopped\n");
    }

    #[test]
    fn a_failed_writer_is_reported_to_the_producer() {
        let record: Outcome<u32, (), ()> = Outcome::Cancelled {};
        let mut writer = std::io::Cursor::new([0_u8; 0]);
        let error = render(&mut writer, true, &record, &|_| String::new()).expect_err("full writer");
        assert_eq!(error.kind(), std::io::ErrorKind::WriteZero);
    }

    #[test]
    fn host_cancellation_decides_the_stream_ending() {
        let cancellation = crate::cancellation::Cancellation::default();
        cancellation.cancel();
        let call = crate::call::Call::served(cancellation);
        let outcome: Outcome<u32, (), ()> =
            Outcome::Unavailable { missing: ait_core::Missing { what: "source".to_owned(), get_it_with: "source".to_owned() } };
        let settled = call.stream(|_| String::new(), |_| outcome);
        assert_eq!(settled.kind, ait_core::OutcomeKind::Cancelled);
        assert_eq!(settled.exit, 130);
        assert_eq!(settled.output(), "");
    }
}
