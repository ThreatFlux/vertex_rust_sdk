//! Server-sent event decoding.
//!
//! Follows the event stream format of the WHATWG HTML standard. Events may be
//! split anywhere by the transport, including inside a character or line end.
//! Every stream of this SDK is read with the decoder here.

use futures_util::{stream, Stream, StreamExt};
use std::{
    fmt,
    str::{self, Utf8Error},
};

/// Why a server-sent event stream ended early.
#[derive(Debug)]
pub enum SseError<E> {
    /// The stream is not valid UTF-8.
    Utf8(Utf8Error),
    /// The underlying byte stream failed.
    Transport(E),
}

impl<E: fmt::Display> fmt::Display for SseError<E> {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Utf8(error) => write!(f, "UTF8 error: {error}"),
            Self::Transport(error) => write!(f, "Transport error: {error}"),
        }
    }
}

impl<E: fmt::Debug + fmt::Display> std::error::Error for SseError<E> {}

/// Decode a byte stream into the data of its events. Event types, IDs and
/// reconnection times are not used by the callers and are skipped. The stream
/// ends after its first error.
pub fn decode<B: AsRef<[u8]>, E>(
    source: impl Stream<Item = Result<B, E>>,
) -> impl Stream<Item = Result<String, SseError<E>>> {
    let state = Some((Box::pin(source), Decoder::default()));
    stream::unfold(state, |state| async move {
        let (mut source, mut decoder) = state?;
        loop {
            match decoder.next_event() {
                Some(Ok(event)) => match data(&event) {
                    Some(data) => return Some((Ok(data), Some((source, decoder)))),
                    None => continue,
                },
                Some(Err(error)) => return Some((Err(SseError::Utf8(error)), None)),
                None => {}
            }
            match source.next().await {
                Some(Ok(chunk)) => decoder.push(chunk.as_ref()),
                Some(Err(error)) => return Some((Err(SseError::Transport(error)), None)),
                // An unfinished event is dropped, but a cut-off character is an error.
                None => {
                    let error = str::from_utf8(&decoder.buffer[decoder.read..]).err()?;
                    return Some((Err(SseError::Utf8(error)), None));
                }
            }
        }
    })
}

/// The `data` fields of an event, joined by line feeds. `None` without any.
fn data(event: &str) -> Option<String> {
    let mut data = None::<String>;
    for line in event.split('\n') {
        let (name, value) = line.split_once(':').unwrap_or((line, ""));
        if name == "data" {
            let value = value.strip_prefix(' ').unwrap_or(value);
            match &mut data {
                Some(data) => {
                    data.push('\n');
                    data.push_str(value);
                }
                None => data = Some(value.to_string()),
            }
        }
    }
    data
}

/// Splits bytes into lines and collects the lines of each event.
#[derive(Default)]
pub struct Decoder {
    /// Received bytes. Decoded ones are removed when the next chunk arrives.
    buffer: Vec<u8>,
    /// Start of the bytes in `buffer` that are not decoded yet.
    read: usize,
    /// Start of the bytes in `buffer` not yet searched for a line end.
    scanned: usize,
    /// Whether the first line was read.
    started: bool,
    /// Whether the last line ended in CR, so that a following LF belongs to it.
    after_cr: bool,
    /// The lines of the current event, each with a line feed.
    event: String,
}

impl Decoder {
    /// Append a chunk. Only this moves unread bytes, so they move at most once
    /// per chunk, however many lines it holds.
    pub fn push(&mut self, chunk: &[u8]) {
        self.buffer.drain(..self.read);
        self.scanned -= self.read;
        self.read = 0;
        self.buffer.extend_from_slice(chunk);
    }

    /// The lines of the next complete event in the buffer, joined by line feeds.
    pub fn next_event(&mut self) -> Option<Result<String, Utf8Error>> {
        loop {
            let end = self.next_line_end()?;
            match self.read_line(end) {
                Ok(true) => {}
                Ok(false) => {
                    if let Some(event) = self.take_event() {
                        return Some(Ok(event));
                    }
                }
                Err(error) => return Some(Err(error)),
            }
        }
    }

    /// The lines of the last event when the stream ends without a blank line.
    pub fn finish(&mut self) -> Option<Result<String, Utf8Error>> {
        let end = self.buffer.len();
        if self.read < end {
            if let Err(error) = self.read_line(end) {
                return Some(Err(error));
            }
        }
        self.take_event().map(Ok)
    }

    /// Where the next complete line in the buffer ends.
    fn next_line_end(&mut self) -> Option<usize> {
        if self.after_cr {
            if *self.buffer.get(self.read)? == b'\n' {
                self.read += 1;
                self.scanned = self.read;
            }
            self.after_cr = false;
        }
        let rest = &self.buffer[self.scanned..];
        let Some(offset) = rest.iter().position(|byte| matches!(byte, b'\r' | b'\n')) else {
            self.scanned = self.buffer.len();
            return None;
        };
        let end = self.scanned + offset;
        self.after_cr = self.buffer[end] == b'\r';
        Some(end)
    }

    /// Add the line up to `end` to the current event. `false` for a blank line.
    fn read_line(&mut self, end: usize) -> Result<bool, Utf8Error> {
        let line = str::from_utf8(&self.buffer[self.read..end]);
        let started = std::mem::replace(&mut self.started, true);
        self.read = self.buffer.len().min(end + 1);
        self.scanned = self.read;
        let line = line?;
        // One byte order mark may precede the first line.
        let marked = if started { None } else { line.strip_prefix('\u{FEFF}') };
        let line = marked.unwrap_or(line);
        if line.is_empty() {
            return Ok(false);
        }
        self.event.push_str(line);
        self.event.push('\n');
        Ok(true)
    }

    fn take_event(&mut self) -> Option<String> {
        let mut event = std::mem::take(&mut self.event);
        event.pop()?;
        Some(event)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    async fn decode_all(chunks: Vec<Vec<u8>>) -> Vec<Result<String, String>> {
        decode(stream::iter(chunks.into_iter().map(Ok::<_, std::io::Error>)))
            .map(|event| event.map_err(|error| error.to_string()))
            .collect()
            .await
    }

    /// Decode as one chunk, as one byte per chunk and split in two at every
    /// position; all must agree.
    async fn events(input: &[u8]) -> Vec<Result<String, String>> {
        let whole = decode_all(vec![input.to_vec()]).await;
        let bytes = input.iter().map(|byte| vec![*byte]).collect();
        assert_eq!(decode_all(bytes).await, whole);
        for index in 0..input.len() {
            let (first, second) = input.split_at(index);
            assert_eq!(decode_all(vec![first.to_vec(), second.to_vec()]).await, whole, "{index}");
        }
        whole
    }

    fn message(data: &str) -> String {
        data.to_string()
    }

    #[tokio::test]
    async fn a_leading_byte_order_mark_is_dropped() {
        let expected = [Ok(message("first")), Ok(message("second"))];
        assert_eq!(events(b"data: first\n\ndata: second\n\n").await, expected);
        assert_eq!(events(b"\xEF\xBB\xBFdata: first\n\ndata: second\n\n").await, expected);
        assert_eq!(events(b"\xEF\xBB\xBF\n\ndata: first\n\ndata: second\n\n").await, expected);
    }

    #[tokio::test]
    async fn only_one_mark_at_the_start_is_special() {
        // A second mark is part of an unknown field name.
        let twice = events(b"\xEF\xBB\xBF\xEF\xBB\xBFdata: a\n\ndata: b\n\n").await;
        assert_eq!(twice, [Ok(message("b"))]);
        let inside = events(b"data: \xEF\xBB\xBFa\n\n\xEF\xBB\xBFdata: b\n\n").await;
        assert_eq!(inside, [Ok(message("\u{FEFF}a"))]);
    }

    #[tokio::test]
    async fn an_empty_stream_has_no_events() {
        assert_eq!(decode_all(Vec::new()).await, []);
        assert_eq!(decode_all(vec![Vec::new(), Vec::new()]).await, []);
        assert_eq!(events(b"\xEF\xBB\xBF").await, []);
        assert_eq!(events(b"\n\r\n\r: comment\n\nevent: named\n\n").await, []);
        // The last event never ended.
        assert_eq!(events(b"data: a\n").await, []);
    }

    #[tokio::test]
    async fn every_line_end_separates_lines_and_events() {
        for end in ["\n", "\r", "\r\n"] {
            let input = ["data: a", "data", "data:  b", "", "data:c", "", ""].join(end);
            let expected = [Ok(message("a\n\n b")), Ok(message("c"))];
            assert_eq!(events(input.as_bytes()).await, expected, "{end:?}");
        }
    }

    #[tokio::test]
    async fn other_fields_do_not_reach_the_data() {
        let input = "event: named\nid: 1\nretry: 250\n: note\ndata: \u{1F980}\n\nid: 2\n\n";
        assert_eq!(events(input.as_bytes()).await, [Ok(message("\u{1F980}"))]);
    }

    /// Moving the unread bytes for every line would copy terabytes here.
    #[tokio::test]
    async fn many_short_lines_in_one_chunk_are_read_in_one_pass() {
        for end in ["\n", "\r", "\r\n"] {
            let blank = end.repeat(1 << 20);
            let input = [&blank, "data: a", end, end, &blank, "data: b", end, end].concat();
            let expected = [Ok(message("a")), Ok(message("b"))];
            assert_eq!(decode_all(vec![input.clone().into_bytes()]).await, expected, "{end:?}");
            // The first event starts in the second chunk.
            let (first, second) = input.as_bytes().split_at(blank.len() + 3);
            assert_eq!(decode_all(vec![first.to_vec(), second.to_vec()]).await, expected);
        }
    }

    #[tokio::test]
    async fn an_error_ends_the_stream() {
        for input in [&b"data: a\n\ndata: \xFF\n\ndata: b\n\n"[..], b"data: a\n\ndata: \xF0\x9F"] {
            let decoded = decode_all(vec![input.to_vec()]).await;
            assert!(matches!(&decoded[..], [Ok(_), Err(error)] if error.starts_with("UTF8 error")));
        }
        let source = stream::iter([Ok("data: a\n\n"), Err("reset"), Ok("data: b\n\n")]);
        let decoded: Vec<_> = decode(source).collect().await;
        assert!(matches!(&decoded[..], [Ok(_), Err(SseError::Transport("reset"))]));
        assert_eq!(SseError::Transport("reset").to_string(), "Transport error: reset");
    }
}
