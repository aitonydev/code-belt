use std::io::Cursor;

use lsp_server::Message;

pub(super) fn decode(frame: &[u8]) -> Result<Message, String> {
    let mut input = Cursor::new(frame);
    match Message::read(&mut input) {
        Ok(Some(message)) => {
            let consumed = usize::try_from(input.position()).map_err(|_| "LSP parser offset does not fit usize".to_owned())?;
            if consumed == frame.len() {
                Ok(message)
            } else {
                Err("LSP parser did not consume the complete bounded frame".to_owned())
            }
        }
        Ok(None) => Err("LSP parser found no complete frame".to_owned()),
        Err(error) => Err(error.to_string()),
    }
}

pub(super) enum FrameStatus<'a> {
    Incomplete,
    Complete(&'a [u8]),
}

pub(super) enum FrameError {
    /// The header itself outgrew the limit, so the frame's length is unknown.
    Limit,
    /// A complete header announced a frame of `frame_len` bytes, longer than the limit.
    Oversized {
        frame_len: usize,
    },
    Malformed,
}

// Message::read resizes its body buffer from Content-Length, so admit a frame first.
pub(super) fn bounded_frame(bytes: &[u8], limit: usize) -> Result<FrameStatus<'_>, FrameError> {
    let mut cursor = 0;
    let mut body_len = None;
    while let Some((next_cursor, line)) = next_header_line(bytes, cursor, limit)? {
        cursor = next_cursor;
        if line.is_empty() {
            return bounded_body(bytes, cursor, body_len, limit);
        }
        read_header_line(line, &mut body_len)?;
        if cursor > limit {
            return Err(FrameError::Limit);
        }
    }
    Ok(FrameStatus::Incomplete)
}

fn next_header_line(bytes: &[u8], start: usize, limit: usize) -> Result<Option<(usize, &str)>, FrameError> {
    let remaining = bytes.get(start..).ok_or(FrameError::Malformed)?;
    let Some(line_feed) = remaining.iter().position(|byte| *byte == b'\n') else {
        if std::str::from_utf8(remaining).is_err_and(|error| error.error_len().is_some()) {
            return Err(FrameError::Malformed);
        }
        return if bytes.len() > limit {
            Err(FrameError::Limit)
        } else {
            Ok(None)
        };
    };
    let line_bytes = remaining
        .get(..line_feed)
        .and_then(|line| line.strip_suffix(b"\r"))
        .ok_or(FrameError::Malformed)?;
    let line = std::str::from_utf8(line_bytes).map_err(|_| FrameError::Malformed)?;
    Ok(Some((start + line_feed + 1, line)))
}

fn read_header_line(line: &str, body_len: &mut Option<usize>) -> Result<(), FrameError> {
    let (header_name, header_value) = line.split_once(": ").ok_or(FrameError::Malformed)?;
    if header_name.eq_ignore_ascii_case("Content-Length") {
        *body_len = Some(
            header_value
                .parse::<usize>()
                .map_err(|_| FrameError::Malformed)?,
        );
    }
    Ok(())
}

fn bounded_body(bytes: &[u8], header_len: usize, body_len: Option<usize>, limit: usize) -> Result<FrameStatus<'_>, FrameError> {
    let body_len = body_len.ok_or(FrameError::Malformed)?;
    if header_len > limit {
        return Err(FrameError::Limit);
    }
    let frame_len = header_len.checked_add(body_len).ok_or(FrameError::Limit)?;
    if frame_len > limit {
        return Err(FrameError::Oversized { frame_len });
    }
    Ok(bytes
        .get(..frame_len)
        .map_or(FrameStatus::Incomplete, FrameStatus::Complete))
}

pub(super) fn header_error(bytes: &[u8]) -> String {
    let mut input = Cursor::new(bytes);
    match Message::read(&mut input) {
        Err(error) => error.to_string(),
        Ok(_) => "malformed LSP header".to_owned(),
    }
}
