use crate::api::sse::Decoder;
use crate::error::{Result, VertexError};
use futures_util::stream::{self, Stream};
use futures_util::StreamExt;
use std::pin::Pin;

/// Trait for parsing raw SSE payloads into strongly typed events.
pub trait SsePayloadParser<T> {
    /// Attempt to parse a raw SSE payload into an event.
    ///
    /// # Errors
    ///
    /// Returns an error when the payload cannot be parsed into the target type.
    fn parse(&self, payload: &str) -> Result<Option<T>>;
}

/// Shared SSE stream state used by streaming APIs.
pub struct SseStreamState<P, T> {
    pub byte_stream: Pin<Box<dyn Stream<Item = reqwest::Result<bytes::Bytes>> + Send>>,
    pub parser: P,
    pub finished: bool,
    decoder: Decoder,
    _marker: std::marker::PhantomData<T>,
}

impl<P, T> SseStreamState<P, T> {
    pub fn new(
        byte_stream: Pin<Box<dyn Stream<Item = reqwest::Result<bytes::Bytes>> + Send>>,
        parser: P,
    ) -> Self {
        Self {
            byte_stream,
            parser,
            finished: false,
            decoder: Decoder::default(),
            _marker: std::marker::PhantomData,
        }
    }

    /// Attempt to parse the next buffered event, passing over those that the
    /// parser skips, such as comments.
    ///
    /// # Errors
    ///
    /// Returns an error when an event is not valid UTF-8 or the underlying parser
    /// fails.
    pub fn try_parsed_event(&mut self) -> Result<Option<T>>
    where
        P: SsePayloadParser<T>,
    {
        loop {
            let mut event = self.decoder.next_event();
            if event.is_none() && self.finished {
                // The last event counts even when no blank line ends it.
                event = self.decoder.finish();
            }
            let Some(event) = event else { return Ok(None) };
            let event =
                event.map_err(|error| VertexError::streaming(format!("UTF8 error: {error}")))?;
            if let Some(event) = self.parser.parse(&event)? {
                return Ok(Some(event));
            }
        }
    }

    /// Advance the underlying byte stream by one chunk.
    ///
    /// # Errors
    ///
    /// Returns an error when the underlying byte stream produces an error.
    pub async fn advance(&mut self) -> Result<bool> {
        match self.byte_stream.as_mut().next().await {
            Some(Ok(bytes)) => {
                self.decoder.push(&bytes);
                Ok(true)
            }
            Some(Err(e)) => Err(VertexError::streaming(format!("Stream error: {e}"))),
            None => {
                self.finished = true;
                Ok(false)
            }
        }
    }

    /// Turn the event stream into a stream of parsed events.
    pub(crate) fn into_events(self) -> Pin<Box<dyn Stream<Item = Result<T>> + Send>>
    where
        P: SsePayloadParser<T> + Send + 'static,
        T: Send + 'static,
    {
        Box::pin(stream::try_unfold(self, |mut state| async move {
            loop {
                if let Some(event) = state.try_parsed_event()? {
                    return Ok(Some((event, state)));
                }
                if state.finished {
                    return Ok(None);
                }
                state.advance().await?;
            }
        }))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use bytes::Bytes;
    use futures_util::stream;

    #[derive(Clone, Default)]
    struct PassthroughParser;

    impl SsePayloadParser<String> for PassthroughParser {
        fn parse(&self, payload: &str) -> Result<Option<String>> {
            Ok(Some(payload.to_string()))
        }
    }

    #[tokio::test]
    async fn parses_events_from_stream_chunks() {
        let chunks = vec![
            Ok(Bytes::from_static(b"data: first\n\n")),
            Ok(Bytes::from_static(b"data: second\n\n")),
        ];
        let byte_stream = Box::pin(stream::iter(chunks));
        let mut state = SseStreamState::new(byte_stream, PassthroughParser);

        assert!(state.advance().await.unwrap());
        let event = state.try_parsed_event().unwrap();
        assert_eq!(event, Some("data: first".to_string()));

        assert!(state.advance().await.unwrap());
        let event = state.try_parsed_event().unwrap();
        assert_eq!(event, Some("data: second".to_string()));
    }

    #[tokio::test]
    async fn indicates_end_of_stream() {
        let byte_stream = Box::pin(stream::iter(vec![Ok(Bytes::from_static(b"data: final"))]));
        let mut state = SseStreamState::new(byte_stream, PassthroughParser);

        // Consume the last chunk and drain buffer without terminator.
        assert!(state.advance().await.unwrap());
        state.finished = true;
        let event = state.try_parsed_event().unwrap();
        assert_eq!(event, Some("data: final".to_string()));

        // No more data should be available after draining.
        assert!(!state.advance().await.unwrap());
        assert!(state.try_parsed_event().unwrap().is_none());
    }

    /// Skips `skip` events, as real parsers skip comments.
    struct SkippingParser;

    impl SsePayloadParser<String> for SkippingParser {
        fn parse(&self, payload: &str) -> Result<Option<String>> {
            Ok((payload != "skip").then(|| payload.to_string()))
        }
    }

    async fn collect(chunks: Vec<&'static [u8]>) -> Vec<String> {
        let chunks: Vec<_> = chunks.into_iter().map(|c| Ok(Bytes::from_static(c))).collect();
        let state = SseStreamState::new(Box::pin(stream::iter(chunks)), SkippingParser);
        state.into_events().map(|event| event.unwrap()).collect().await
    }

    #[tokio::test]
    async fn characters_split_between_chunks_stay_whole() {
        let text = "data: Grüße 🦀\n\n".as_bytes();
        for split in 1..text.len() {
            let (first, second) = text.split_at(split);
            assert_eq!(collect(vec![first, second]).await, ["data: Grüße 🦀"]);
        }
    }

    #[tokio::test]
    async fn a_byte_order_mark_does_not_hide_the_first_event() {
        let chunks: Vec<&[u8]> = vec![b"\xef", b"\xbb\xbf", b"data: 1\n\n", b"\xef\xbb\xbf2"];
        assert_eq!(collect(chunks).await, ["data: 1", "\u{feff}2"]);
    }

    #[tokio::test]
    async fn events_end_with_any_line_ending() {
        let text =
            b"data: 1\n\r\ndata: 2\r\n\ndata: 3\r\rdata: 4\r\n\r\nid: 5\rdata: 5\n\ndata: 6\r\n\r";
        let expected = ["data: 1", "data: 2", "data: 3", "data: 4", "id: 5\ndata: 5", "data: 6"];
        for split in 0..text.len() {
            let (first, second) = text.split_at(split);
            assert_eq!(collect(vec![first, second]).await, expected, "split at {split}");
        }
        assert_eq!(collect(text.chunks(1).collect()).await, expected);
    }

    #[tokio::test]
    async fn an_event_does_not_wait_for_the_next_one() {
        for end in ["\n\n", "\r\n\r\n", "\r\r", "\n\r\n", "\r\n\r"] {
            let chunk = Ok(Bytes::from(format!("data: 1{end}")));
            let mut state =
                SseStreamState::new(Box::pin(stream::iter(vec![chunk])), PassthroughParser);
            assert!(state.advance().await.unwrap());
            assert_eq!(state.try_parsed_event().unwrap().as_deref(), Some("data: 1"), "{end:?}");
        }
    }

    #[tokio::test]
    async fn text_that_is_not_utf_8_is_an_error() {
        for input in [&b"one\n\na\xffb\n\ntwo\n\n"[..], b"one\n\nc\xf0\x9f"] {
            let chunk = Ok(Bytes::from_static(input));
            let state = SseStreamState::new(Box::pin(stream::iter(vec![chunk])), SkippingParser);
            let events: Vec<_> = state.into_events().collect().await;
            assert_eq!(events[0].as_ref().unwrap(), "one");
            assert!(events[1].as_ref().unwrap_err().to_string().contains("UTF8 error"));
            assert_eq!(events.len(), 2);
        }
    }

    /// Moving the unread bytes for every line would copy terabytes here.
    #[tokio::test]
    async fn many_blank_lines_are_read_in_one_pass() {
        let mut input = "\n".repeat(4 << 20).into_bytes();
        input.extend_from_slice(b"one\n\n");
        let input: &'static [u8] = input.leak();
        assert_eq!(collect(vec![input, input]).await, ["one", "one"]);
    }

    #[tokio::test]
    async fn no_event_is_lost_after_skipped_ones() {
        let chunk: &[u8] = b"skip\n\nskip\n\none\n\n\n\nskip\r\n\r\ntwo\n\nskip\n\nthree";
        assert_eq!(collect(vec![chunk]).await, ["one", "two", "three"]);
    }

    #[test]
    fn ignores_empty_events() {
        let byte_stream = Box::pin(stream::iter(Vec::<reqwest::Result<Bytes>>::new()));
        let mut state = SseStreamState::new(byte_stream, PassthroughParser);

        state.decoder.push(b"\n\n");
        state.finished = true;
        assert!(state.try_parsed_event().unwrap().is_none());
    }
}
