use std::fmt;

use bytes::{Buf, BufMut, Bytes, BytesMut};
use tokio_util::codec::{Decoder, Encoder};

use crate::frame::Frame;

/// Default maximum allowed frame body length (64 MiB).
pub const DEFAULT_MAX_FRAME_SIZE: usize = 64 * 1024 * 1024;

/// Maximum length of the decimal size line before the first `\n`, matching `cockpit-bridge`.
const MAX_SIZE_LINE_BYTES: usize = 10;

/// Errors produced by [`CockpitCodec`] during framing or validation.
#[derive(Debug, thiserror::Error)]
pub enum CodecError {
    #[error("frame size header exceeds {MAX_SIZE_LINE_BYTES} bytes")]
    SizeLineTooLong,
    #[error("invalid frame length header: {0}")]
    InvalidLength(String),
    #[error("frame body exceeds maximum allowed size ({len} > {max})")]
    FrameTooLarge { len: usize, max: usize },
    #[error("frame body is missing channel separator newline")]
    MissingChannelSeparator,
    #[error("invalid channel identifier (must be single-line ASCII)")]
    InvalidChannelId,
    #[error("I/O error: {0}")]
    Io(#[from] std::io::Error),
}

/// Tokio `Decoder` / `Encoder` for Cockpit's length-prefixed wire format:
/// `<byte-length>\n<channel-id>\n<payload>`
///
/// `<byte-length>` counts the bytes of `<channel-id>\n<payload>` (everything
/// after the first `\n`).
#[derive(Debug, Clone)]
pub struct CockpitCodec {
    max_frame_size: usize,
}

impl Default for CockpitCodec {
    fn default() -> Self {
        Self::new()
    }
}

impl CockpitCodec {
    /// Creates a codec with [`DEFAULT_MAX_FRAME_SIZE`].
    pub fn new() -> Self {
        Self {
            max_frame_size: DEFAULT_MAX_FRAME_SIZE,
        }
    }

    /// Creates a codec with a custom maximum frame body length in bytes.
    pub fn with_max_frame_size(max_frame_size: usize) -> Self {
        Self { max_frame_size }
    }

    /// Returns the configured maximum frame body size in bytes.
    pub fn max_frame_size(&self) -> usize {
        self.max_frame_size
    }

    /// Validates a Cockpit channel ID (single-line ASCII without NUL).
    pub fn validate_channel(channel: &str) -> Result<(), CodecError> {
        if !channel.is_ascii() || channel.bytes().any(|b| matches!(b, b'\n' | b'\r' | b'\0')) {
            return Err(CodecError::InvalidChannelId);
        }
        Ok(())
    }

    /// Parses an unprefixed `<channel-id>\n<payload>` body into a [`Frame`].
    pub fn decode_frame_body(body: Bytes) -> Result<Frame, CodecError> {
        let Some(sep) = body.iter().position(|&b| b == b'\n') else {
            return Err(CodecError::MissingChannelSeparator);
        };
        let channel_bytes = &body[..sep];
        let channel =
            std::str::from_utf8(channel_bytes).map_err(|_| CodecError::InvalidChannelId)?;
        Self::validate_channel(channel)?;
        let channel = channel.to_owned();
        let payload = body.slice(sep + 1..);
        Ok(Frame { channel, payload })
    }

    /// Zero-copy normalization of an owned WebSocket `/cockpit/socket` frame
    /// (`<channel>\n<payload>`) into a [`Frame`], applying the same validation
    /// and frame size bounds as [`CockpitCodec::decode`].
    pub fn decode_ws_bytes(&mut self, ws_body: Bytes) -> Result<Frame, CodecError> {
        if ws_body.is_empty() {
            return Err(CodecError::MissingChannelSeparator);
        }
        if ws_body.len() > self.max_frame_size {
            return Err(CodecError::FrameTooLarge {
                len: ws_body.len(),
                max: self.max_frame_size,
            });
        }
        Self::decode_frame_body(ws_body)
    }

    /// Normalizes a raw WebSocket `/cockpit/socket` frame (`<channel>\n<payload>`)
    /// into a [`Frame`].
    pub fn decode_ws_frame(&mut self, ws_body: &[u8]) -> Result<Frame, CodecError> {
        self.decode_ws_bytes(Bytes::copy_from_slice(ws_body))
    }

    /// Encodes a [`Frame`] through `CockpitCodec` and strips the `<len>\n` prefix
    /// to yield the `<channel>\n<payload>` body expected by WebSocket `/cockpit/socket`.
    pub fn encode_ws_frame(&mut self, frame: Frame) -> Result<Bytes, CodecError> {
        Self::validate_channel(&frame.channel)?;
        let body_len = frame.channel.len() + 1 + frame.payload.len();
        if body_len > self.max_frame_size {
            return Err(CodecError::FrameTooLarge {
                len: body_len,
                max: self.max_frame_size,
            });
        }
        let mut buf = BytesMut::with_capacity(body_len);
        buf.put_slice(frame.channel.as_bytes());
        buf.put_u8(b'\n');
        buf.put_slice(&frame.payload);
        Ok(buf.freeze())
    }
}

impl Decoder for CockpitCodec {
    type Item = Frame;
    type Error = CodecError;

    fn decode(&mut self, src: &mut BytesMut) -> Result<Option<Self::Item>, Self::Error> {
        if src.is_empty() {
            return Ok(None);
        }

        let search_limit = src.len().min(MAX_SIZE_LINE_BYTES + 1);
        let nl = match src[..search_limit].iter().position(|&b| b == b'\n') {
            Some(pos) => pos,
            None => {
                // Validate buffered bytes eagerly so garbage streams fail immediately.
                if !src[..search_limit].iter().all(|b| b.is_ascii_digit()) {
                    let bad = String::from_utf8_lossy(&src[..search_limit]).into_owned();
                    return Err(CodecError::InvalidLength(bad));
                }
                if src.len() >= MAX_SIZE_LINE_BYTES {
                    return Err(CodecError::SizeLineTooLong);
                }
                return Ok(None);
            }
        };

        if nl == 0 || nl >= MAX_SIZE_LINE_BYTES {
            return Err(if nl == 0 {
                CodecError::InvalidLength("<empty>".into())
            } else {
                CodecError::SizeLineTooLong
            });
        }

        let len_bytes = &src[..nl];
        if !len_bytes.iter().all(|b| b.is_ascii_digit()) {
            let bad = String::from_utf8_lossy(len_bytes).into_owned();
            return Err(CodecError::InvalidLength(bad));
        }

        let len_str = std::str::from_utf8(len_bytes)
            .map_err(|_| CodecError::InvalidLength("non-utf8".into()))?;
        let body_len: usize = len_str
            .parse()
            .map_err(|_| CodecError::InvalidLength(len_str.to_owned()))?;

        if body_len == 0 {
            return Err(CodecError::MissingChannelSeparator);
        }
        if body_len > self.max_frame_size {
            return Err(CodecError::FrameTooLarge {
                len: body_len,
                max: self.max_frame_size,
            });
        }

        let total_len = nl + 1 + body_len;
        if src.len() < total_len {
            src.reserve(total_len - src.len());
            return Ok(None);
        }

        src.advance(nl + 1);
        let body = src.split_to(body_len).freeze();
        Self::decode_frame_body(body).map(Some)
    }
}

impl Encoder<Frame> for CockpitCodec {
    type Error = CodecError;

    fn encode(&mut self, frame: Frame, dst: &mut BytesMut) -> Result<(), Self::Error> {
        Self::validate_channel(&frame.channel)?;
        let body_len = frame.channel.len() + 1 + frame.payload.len();
        if body_len > self.max_frame_size {
            return Err(CodecError::FrameTooLarge {
                len: body_len,
                max: self.max_frame_size,
            });
        }

        // Write `<byte-length>\n<channel>\n<payload>`.
        let mut len_buf = SmallUsizeBuf::new();
        let len_bytes = len_buf.format(body_len);
        dst.reserve(len_bytes.len() + 1 + body_len);
        dst.put_slice(len_bytes);
        dst.put_u8(b'\n');
        dst.put_slice(frame.channel.as_bytes());
        dst.put_u8(b'\n');
        dst.put_slice(&frame.payload);
        Ok(())
    }
}

struct SmallUsizeBuf {
    buf: [u8; 24],
}

impl SmallUsizeBuf {
    fn new() -> Self {
        Self { buf: [0u8; 24] }
    }

    fn format(&mut self, n: usize) -> &[u8] {
        struct SliceWriter<'a>(&'a mut [u8], usize);
        impl fmt::Write for SliceWriter<'_> {
            fn write_str(&mut self, s: &str) -> fmt::Result {
                let bytes = s.as_bytes();
                let end = self.1 + bytes.len();
                self.0[self.1..end].copy_from_slice(bytes);
                self.1 = end;
                Ok(())
            }
        }
        let mut w = SliceWriter(&mut self.buf, 0);
        let _ = fmt::write(&mut w, format_args!("{n}"));
        let written = w.1;
        &self.buf[..written]
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn roundtrip_single_control_and_channel_frames() {
        let mut codec = CockpitCodec::new();
        let ctrl = Frame::control(br#"{"command":"init","version":1}"#.as_slice());
        let mut buf = BytesMut::new();
        codec.encode(ctrl.clone(), &mut buf).unwrap();
        assert_eq!(&buf[..], b"31\n\n{\"command\":\"init\",\"version\":1}");
        let decoded = codec.decode(&mut buf).unwrap().unwrap();
        assert_eq!(decoded, ctrl);
        assert!(buf.is_empty());

        let data = Frame::channel("ch1", b"\x00\xffhello\nworld".as_slice());
        codec.encode(data.clone(), &mut buf).unwrap();
        assert_eq!(&buf[..], b"17\nch1\n\x00\xffhello\nworld");
        let decoded_data = codec.decode(&mut buf).unwrap().unwrap();
        assert_eq!(decoded_data, data);
        assert!(buf.is_empty());
    }

    #[test]
    fn decode_fragmented_frames_byte_by_byte() {
        let mut codec = CockpitCodec::new();
        let expected = Frame::channel("dbus-1", br#"{"reply":[[]],"id":"1"}"#.as_slice());

        let mut wire = BytesMut::new();
        codec.encode(expected.clone(), &mut wire).unwrap();

        let mut partial = BytesMut::new();
        let mut decoded = None;
        for &byte in &wire[..] {
            partial.put_u8(byte);
            if let Some(frame) = codec.decode(&mut partial).unwrap() {
                assert!(decoded.is_none());
                decoded = Some(frame);
            }
        }
        assert_eq!(decoded, Some(expected));
        assert!(partial.is_empty());
    }

    #[test]
    fn decode_coalesced_frames_in_single_buffer() {
        let mut codec = CockpitCodec::new();
        let frames = vec![
            Frame::control(br#"{"command":"init","version":1}"#.as_slice()),
            Frame::channel("1:0", b"line 1\nline 2\n".as_slice()),
            Frame::control(br#"{"command":"ping"}"#.as_slice()),
            Frame::channel("bin-9", Bytes::from_static(&[0, 1, 2, 10, 255])),
        ];

        let mut coalesced = BytesMut::new();
        for f in &frames {
            codec.encode(f.clone(), &mut coalesced).unwrap();
        }

        let mut out = Vec::new();
        while let Some(f) = codec.decode(&mut coalesced).unwrap() {
            out.push(f);
        }
        assert_eq!(out, frames);
        assert!(coalesced.is_empty());
    }

    #[test]
    fn ws_normalization_roundtrip_and_numeric_channel_safety() {
        let mut codec = CockpitCodec::new();
        let frames = vec![
            Frame::control(br#"{"command":"init","version":1}"#.as_slice()),
            // Numeric channel ID must not be confused with length prefix on WS path.
            Frame::channel("12", b"payload".as_slice()),
        ];

        for frame in frames {
            let ws_bytes = codec.encode_ws_frame(frame.clone()).unwrap();
            let decoded = codec.decode_ws_frame(&ws_bytes).unwrap();
            assert_eq!(decoded, frame);
            let decoded_zc = codec.decode_ws_bytes(ws_bytes).unwrap();
            assert_eq!(decoded_zc, frame);
        }
    }

    #[test]
    fn rejects_malformed_frames() {
        let mut codec = CockpitCodec::with_max_frame_size(16);

        let mut bad_len = BytesMut::from(&b"abc\n\n{}"[..]);
        assert!(matches!(
            codec.decode(&mut bad_len),
            Err(CodecError::InvalidLength(_))
        ));

        let mut too_long_header = BytesMut::from(&b"1234567890\n"[..]);
        assert!(matches!(
            codec.decode(&mut too_long_header),
            Err(CodecError::SizeLineTooLong)
        ));

        let mut too_big = BytesMut::from(&b"17\nch\n1234567890123"[..]);
        assert!(matches!(
            codec.decode(&mut too_big),
            Err(CodecError::FrameTooLarge { len: 17, max: 16 })
        ));

        let mut missing_sep = BytesMut::from(&b"5\nhello"[..]);
        assert!(matches!(
            codec.decode(&mut missing_sep),
            Err(CodecError::MissingChannelSeparator)
        ));

        let mut dst = BytesMut::new();
        assert!(matches!(
            codec.encode(Frame::channel("bad\nch", b"x".as_slice()), &mut dst),
            Err(CodecError::InvalidChannelId)
        ));
    }

    #[test]
    fn rejects_oversized_stdio_and_ws_frames() {
        let mut codec = CockpitCodec::with_max_frame_size(12);
        let big = Frame::channel("ch", b"0123456789ab".as_slice());

        let mut dst = BytesMut::new();
        assert!(matches!(
            codec.encode(big.clone(), &mut dst),
            Err(CodecError::FrameTooLarge { len: 15, max: 12 })
        ));
        assert!(matches!(
            codec.encode_ws_frame(big),
            Err(CodecError::FrameTooLarge { len: 15, max: 12 })
        ));
        assert!(matches!(
            codec.decode_ws_bytes(Bytes::from_static(b"ch\n0123456789ab")),
            Err(CodecError::FrameTooLarge { len: 15, max: 12 })
        ));
    }
}
