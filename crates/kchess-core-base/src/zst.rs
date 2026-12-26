use std::io::{self, BufRead, BufReader, Read, Seek, SeekFrom};

use ruzstd::decoding::StreamingDecoder;
use ruzstd::decoding::errors::{FrameDecoderError, ReadFrameHeaderError};

const CHUNK: usize = 64 * 1024;

fn invalid(message: impl Into<Box<dyn std::error::Error + Send + Sync>>) -> io::Error {
    io::Error::new(io::ErrorKind::InvalidData, message)
}

pub fn decode(source: impl Read, mut sink: impl FnMut(&[u8]) -> io::Result<()>) -> io::Result<()> {
    let mut source = BufReader::new(source);
    let mut buf = vec![0u8; CHUNK];
    while !source.fill_buf()?.is_empty() {
        let mut frame = match StreamingDecoder::new(&mut source) {
            Ok(frame) => frame,
            Err(FrameDecoderError::ReadFrameHeaderError(ReadFrameHeaderError::SkipFrame {
                length,
                ..
            })) => {
                let skipped =
                    io::copy(&mut (&mut source).take(u64::from(length)), &mut io::sink())?;
                if skipped != u64::from(length) {
                    return Err(invalid("truncated skippable frame"));
                }
                continue;
            }
            Err(cause) => return Err(invalid(cause)),
        };
        loop {
            let n = frame.read(&mut buf)?;
            if n == 0 {
                break;
            }
            sink(&buf[..n])?;
        }
        let decoder = &frame.decoder;
        if let (Some(expected), Some(actual)) = (
            decoder.get_checksum_from_data(),
            decoder.get_calculated_checksum(),
        ) && expected != actual
        {
            return Err(invalid("zstd content checksum mismatch"));
        }
    }
    Ok(())
}

pub struct ChannelReader {
    receive: tokio::sync::mpsc::Receiver<io::Result<bytes::Bytes>>,
    chunk: bytes::Bytes,
}

impl ChannelReader {
    pub fn new(receive: tokio::sync::mpsc::Receiver<io::Result<bytes::Bytes>>) -> ChannelReader {
        ChannelReader {
            receive,
            chunk: bytes::Bytes::new(),
        }
    }
}

impl Read for ChannelReader {
    fn read(&mut self, out: &mut [u8]) -> io::Result<usize> {
        while self.chunk.is_empty() {
            match self.receive.blocking_recv() {
                Some(chunk) => self.chunk = chunk?,
                None => return Ok(0),
            }
        }
        let n = out.len().min(self.chunk.len());
        out[..n].copy_from_slice(&self.chunk.split_to(n));
        Ok(n)
    }
}

impl Seek for ChannelReader {
    fn seek(&mut self, _: SeekFrom) -> io::Result<u64> {
        Err(io::Error::new(
            io::ErrorKind::Unsupported,
            "a download is read front to back",
        ))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use ruzstd::encoding::{CompressionLevel, compress_to_vec};

    fn decoded(input: &[u8]) -> io::Result<Vec<u8>> {
        let mut out = Vec::new();
        decode(input, |chunk| {
            out.extend_from_slice(chunk);
            Ok(())
        })?;
        Ok(out)
    }

    fn frame(text: &[u8]) -> Vec<u8> {
        compress_to_vec(text, CompressionLevel::Fastest)
    }

    #[test]
    fn decodes_concatenated_and_skippable_frames() {
        let large: Vec<u8> = (0..300_000u32)
            .flat_map(|i| (i % 251).to_le_bytes())
            .collect();
        let mut input = frame(b"PuzzleId,FEN\n");
        input.extend_from_slice(&0x184D_2A50u32.to_le_bytes());
        input.extend_from_slice(&3u32.to_le_bytes());
        input.extend_from_slice(b"xyz");
        input.extend_from_slice(&frame(&large));
        let mut expected = b"PuzzleId,FEN\n".to_vec();
        expected.extend_from_slice(&large);
        assert_eq!(decoded(&input).expect("decode"), expected);
    }

    #[test]
    fn rejects_garbage_and_truncation() {
        assert!(decoded(b"not zstd at all").is_err());
        let whole = frame(&[b'a'; 10_000]);
        assert!(decoded(&whole[..whole.len() - 3]).is_err());
        let mut skippable = 0x184D_2A50u32.to_le_bytes().to_vec();
        skippable.extend_from_slice(&10u32.to_le_bytes());
        skippable.extend_from_slice(b"short");
        assert!(decoded(&skippable).is_err());
    }

    #[test]
    fn channel_reader_reassembles_chunks() {
        let (send, receive) = tokio::sync::mpsc::channel(4);
        let input = frame(b"a,b,c\n1,2,3\n");
        let feeder = std::thread::spawn(move || {
            for piece in input.chunks(3) {
                send.blocking_send(Ok(bytes::Bytes::copy_from_slice(piece)))
                    .expect("send");
            }
        });
        let mut out = Vec::new();
        decode(ChannelReader::new(receive), |chunk| {
            out.extend_from_slice(chunk);
            Ok(())
        })
        .expect("decode");
        feeder.join().expect("feeder");
        assert_eq!(out, b"a,b,c\n1,2,3\n");
    }
}
