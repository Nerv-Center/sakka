//! Incremental, bounded LSP Content-Length framing for untrusted worker output.

pub(super) const MAX_HEADER: usize = 8 * 1024;
pub(super) const MAX_FRAME: usize = 4 * 1024 * 1024;

#[derive(Debug, PartialEq)]
pub(super) enum LspFrameError {
    HeaderLimit,
    FrameLimit,
    MalformedLength,
    Truncated,
    InvalidUtf8,
}

#[derive(Default)]
pub(super) struct FrameDecoder {
    header: Vec<u8>,
    body: Vec<u8>,
    length: Option<usize>,
}
impl FrameDecoder {
    pub fn push(&mut self, mut bytes: &[u8]) -> Result<Vec<Vec<u8>>, LspFrameError> {
        let mut frames = Vec::new();
        let mut emitted = 0;
        while !bytes.is_empty() {
            if let Some(length) = self.length {
                let count = bytes.len().min(length - self.body.len());
                self.body.extend_from_slice(&bytes[..count]);
                bytes = &bytes[count..];
                if self.body.len() == length {
                    std::str::from_utf8(&self.body).map_err(|_| LspFrameError::InvalidUtf8)?;
                    emitted += length;
                    if emitted > 2 * MAX_FRAME || frames.len() >= MAX_HEADER {
                        return Err(LspFrameError::FrameLimit);
                    }
                    frames.push(std::mem::take(&mut self.body));
                    self.length = None;
                }
            } else {
                if self.header.len() == MAX_HEADER {
                    return Err(LspFrameError::HeaderLimit);
                }
                self.header.push(bytes[0]);
                bytes = &bytes[1..];
                if self.header.ends_with(b"\r\n\r\n") {
                    let text = std::str::from_utf8(&self.header)
                        .map_err(|_| LspFrameError::MalformedLength)?;
                    let mut length = None;
                    for line in text.split("\r\n").filter(|line| !line.is_empty()) {
                        let (name, value) =
                            line.split_once(':').ok_or(LspFrameError::MalformedLength)?;
                        if name.eq_ignore_ascii_case("Content-Length") {
                            if length.is_some() {
                                return Err(LspFrameError::MalformedLength);
                            }
                            let value = value.trim();
                            if value.is_empty() || !value.bytes().all(|byte| byte.is_ascii_digit())
                            {
                                return Err(LspFrameError::MalformedLength);
                            }
                            length = Some(
                                value
                                    .parse::<usize>()
                                    .map_err(|_| LspFrameError::MalformedLength)?,
                            );
                        }
                    }
                    let length = length.ok_or(LspFrameError::MalformedLength)?;
                    if length == 0 {
                        return Err(LspFrameError::MalformedLength);
                    }
                    if length > MAX_FRAME {
                        return Err(LspFrameError::FrameLimit);
                    }
                    self.header.clear();
                    self.length = Some(length);
                }
            }
        }
        Ok(frames)
    }
    pub fn finish(&self) -> Result<(), LspFrameError> {
        if self.length.is_some() || !self.header.is_empty() {
            Err(LspFrameError::Truncated)
        } else {
            Ok(())
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn incomplete_headers_and_declared_lengths_are_bounded() {
        assert_eq!(
            FrameDecoder::default().push(&vec![b'x'; MAX_HEADER + 1]),
            Err(LspFrameError::HeaderLimit)
        );
        assert_eq!(
            FrameDecoder::default()
                .push(format!("Content-Length: {}\r\n\r\n", MAX_FRAME + 1).as_bytes()),
            Err(LspFrameError::FrameLimit)
        );
        for header in [
            "Content-Length: 18446744073709551616\r\n\r\n",
            "Content-Length: -1\r\n\r\n",
            "Content-Length: 1\r\nContent-Length: 1\r\n\r\n",
            "Other: 5\r\n\r\n",
        ] {
            assert_eq!(
                FrameDecoder::default().push(header.as_bytes()),
                Err(LspFrameError::MalformedLength)
            );
        }
    }
    #[test]
    fn fragments_round_trip_and_truncation_is_not_success() {
        let content = "{\"text\":\"桜\"}";
        let wire = super::super::lsp_frame(content.as_bytes());
        let mut decoder = FrameDecoder::default();
        let mut frames = Vec::new();
        for byte in &wire {
            frames.extend(decoder.push(&[*byte]).unwrap());
        }
        assert_eq!(frames, vec![content.as_bytes().to_vec()]);
        decoder.finish().unwrap();
        decoder.push(b"Content-Length: 5\r\n\r\nx").unwrap();
        assert_eq!(decoder.finish(), Err(LspFrameError::Truncated));
        assert_eq!(
            FrameDecoder::default().push(b"Content-Length: 1\r\n\r\n\xff"),
            Err(LspFrameError::InvalidUtf8)
        );
    }
}
