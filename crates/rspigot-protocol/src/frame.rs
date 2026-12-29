use std::cell::RefCell;

use aes::Aes128;
use cfb8::cipher::consts::U1;
use cfb8::cipher::inout::InOutBuf;
use cfb8::cipher::{BlockDecryptMut, BlockEncryptMut, KeyIvInit};
use flate2::{Compress, Decompress, FlushCompress, FlushDecompress, Status};

use crate::codec::{DecodeError, VarInt, read_varint, write_varint};
use crate::crypto::StreamKey;

pub const MAX_FRAME_LEN: usize = 2_097_151;
pub const MAX_DECOMPRESSED_LEN: usize = 8_388_608;
const MAX_FRAME_LEN_BYTES: usize = 3;

type Encryptor = cfb8::Encryptor<Aes128>;
type Decryptor = cfb8::Decryptor<Aes128>;

#[derive(Debug, thiserror::Error)]
pub enum FrameError {
    #[error("frame length is wider than 21 bits")]
    LengthTooWide,
    #[error("frame length cannot be zero")]
    EmptyFrame,
    #[error("frame of {0} bytes exceeds the maximum of {MAX_FRAME_LEN}")]
    FrameTooLarge(usize),
    #[error("packet of {0} bytes exceeds the maximum of {MAX_DECOMPRESSED_LEN}")]
    PacketTooLarge(usize),
    #[error("badly compressed packet: size {size} is below the threshold {threshold}")]
    BelowThreshold { size: i32, threshold: usize },
    #[error("badly compressed packet: size {0} exceeds the maximum of {MAX_DECOMPRESSED_LEN}")]
    DecompressedTooLarge(usize),
    #[error("badly compressed packet: inflated {actual} bytes, expected {expected}")]
    DecompressedLengthMismatch { expected: usize, actual: usize },
    #[error("invalid data length: {0}")]
    DataLength(#[from] DecodeError),
    #[error("zlib compression failed: {0}")]
    Compress(#[from] flate2::CompressError),
    #[error("zlib decompression failed: {0}")]
    Decompress(#[from] flate2::DecompressError),
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Compression {
    pub threshold: usize,
    pub level: u32,
}

pub fn build_frame(
    packet: &[u8],
    compression: Option<Compression>,
    out: &mut Vec<u8>,
) -> Result<(), FrameError> {
    SHARED_DEFLATE.with(|shared| {
        let (deflater, scratch) = &mut *shared.borrow_mut();
        write_frame(packet, compression, deflater, scratch, out)
    })
}

thread_local! {
    static SHARED_DEFLATE: RefCell<(Deflater, Vec<u8>)> = RefCell::new((Deflater::default(), Vec::new()));
}

fn write_frame(
    packet: &[u8],
    compression: Option<Compression>,
    deflater: &mut Deflater,
    scratch: &mut Vec<u8>,
    out: &mut Vec<u8>,
) -> Result<(), FrameError> {
    let Some(compression) = compression else {
        return write_length_prefixed(&[], packet, out);
    };
    if packet.len() > MAX_DECOMPRESSED_LEN {
        return Err(FrameError::PacketTooLarge(packet.len()));
    }
    if packet.len() < compression.threshold {
        return write_length_prefixed(&[0], packet, out);
    }
    scratch.clear();
    write_varint(packet.len() as i32, scratch);
    deflater.deflate(compression.level, packet, scratch)?;
    write_length_prefixed(&[], scratch, out)
}

fn write_length_prefixed(head: &[u8], body: &[u8], out: &mut Vec<u8>) -> Result<(), FrameError> {
    let len = head.len() + body.len();
    if len > MAX_FRAME_LEN {
        return Err(FrameError::FrameTooLarge(len));
    }
    out.reserve(MAX_FRAME_LEN_BYTES + len);
    write_varint(len as i32, out);
    out.extend_from_slice(head);
    out.extend_from_slice(body);
    Ok(())
}

#[derive(Default)]
struct Deflater {
    state: Option<(u32, Compress)>,
}

impl Deflater {
    fn deflate(&mut self, level: u32, input: &[u8], out: &mut Vec<u8>) -> Result<(), FrameError> {
        let compress = match &mut self.state {
            Some((current, compress)) if *current == level => {
                compress.reset();
                compress
            }
            slot => {
                &mut slot
                    .insert((level, Compress::new(flate2::Compression::new(level), true)))
                    .1
            }
        };
        loop {
            let consumed = compress.total_in() as usize;
            out.reserve((input.len() - consumed) / 2 + 64);
            let status = compress.compress_vec(&input[consumed..], out, FlushCompress::Finish)?;
            if status == Status::StreamEnd {
                return Ok(());
            }
        }
    }
}

fn read_frame_length(available: &[u8]) -> Result<Option<(usize, usize)>, FrameError> {
    let mut len = 0usize;
    for (index, byte) in available.iter().take(MAX_FRAME_LEN_BYTES).enumerate() {
        len |= usize::from(byte & 0x7F) << (7 * index);
        if byte & 0x80 == 0 {
            if len == 0 {
                return Err(FrameError::EmptyFrame);
            }
            return Ok(Some((len, index + 1)));
        }
    }
    if available.len() >= MAX_FRAME_LEN_BYTES {
        Err(FrameError::LengthTooWide)
    } else {
        Ok(None)
    }
}

fn inflate(
    mut frame: &[u8],
    threshold: usize,
    inflater: &mut Option<Decompress>,
) -> Result<Vec<u8>, FrameError> {
    let data_len = read_varint(&mut frame)?;
    if data_len == 0 {
        return Ok(frame.to_vec());
    }
    let expected = usize::try_from(data_len)
        .ok()
        .filter(|len| *len >= threshold)
        .ok_or(FrameError::BelowThreshold {
            size: data_len,
            threshold,
        })?;
    if expected > MAX_DECOMPRESSED_LEN {
        return Err(FrameError::DecompressedTooLarge(expected));
    }
    let inflater = inflater.get_or_insert_with(|| Decompress::new(true));
    inflater.reset(true);
    let mut packet = vec![0u8; expected];
    loop {
        let read = inflater.total_in() as usize;
        let written = inflater.total_out() as usize;
        let status = inflater.decompress(
            &frame[read..],
            &mut packet[written..],
            FlushDecompress::Finish,
        )?;
        let produced = inflater.total_out() as usize;
        let stalled = inflater.total_in() as usize == read && produced == written;
        if status == Status::StreamEnd || stalled || produced == expected {
            break;
        }
    }
    let actual = inflater.total_out() as usize;
    if actual != expected {
        return Err(FrameError::DecompressedLengthMismatch { expected, actual });
    }
    Ok(packet)
}

const PEEK_LEN: usize = 5;

fn peek_packet_id(
    body: &[u8],
    threshold: Option<usize>,
    inflater: &mut Option<Decompress>,
    inflated: &mut u64,
) -> Result<Option<i32>, FrameError> {
    let Some(threshold) = threshold else {
        return Ok(read_id(body));
    };
    let mut rest = body;
    let data_len = read_varint(&mut rest)?;
    if data_len == 0 {
        return Ok(read_id(rest));
    }
    let expected = usize::try_from(data_len)
        .ok()
        .filter(|len| *len >= threshold)
        .ok_or(FrameError::BelowThreshold {
            size: data_len,
            threshold,
        })?;
    if expected > MAX_DECOMPRESSED_LEN {
        return Err(FrameError::DecompressedTooLarge(expected));
    }
    let inflater = inflater.get_or_insert_with(|| Decompress::new(true));
    inflater.reset(true);
    let mut head = [0u8; PEEK_LEN];
    let wanted = expected.min(PEEK_LEN);
    match inflater.decompress(rest, &mut head[..wanted], FlushDecompress::None)? {
        Status::Ok | Status::BufError | Status::StreamEnd => {}
    }
    let produced = inflater.total_out() as usize;
    *inflated += produced as u64;
    Ok(read_id(&head[..produced]))
}

fn read_id(bytes: &[u8]) -> Option<i32> {
    VarInt::decode_partial(bytes)
        .ok()
        .flatten()
        .map(|(id, _)| id)
}

fn encrypt(encryptor: &mut Option<Encryptor>, data: &mut [u8]) {
    if let Some(encryptor) = encryptor {
        let (blocks, _) = InOutBuf::from(data).into_chunks::<U1>();
        encryptor.encrypt_blocks_inout_mut(blocks);
    }
}

fn decrypt(decryptor: &mut Option<Decryptor>, data: &mut [u8]) {
    if let Some(decryptor) = decryptor {
        let (blocks, _) = InOutBuf::from(data).into_chunks::<U1>();
        decryptor.decrypt_blocks_inout_mut(blocks);
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Frame {
    Packet(Vec<u8>),
    Raw(RawFrame),
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RawFrame {
    pub packet_id: i32,
    pub wire: Vec<u8>,
}

#[derive(Default)]
pub struct FrameEncoder {
    compression: Option<Compression>,
    deflated: u64,
    encryptor: Option<Encryptor>,
    deflater: Deflater,
    scratch: Vec<u8>,
}

impl FrameEncoder {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn set_compression(&mut self, compression: Option<Compression>) {
        self.compression = compression;
    }

    pub fn enable_encryption(&mut self, shared_secret: &[u8; 16]) {
        self.encryptor = Some(Encryptor::new(shared_secret.into(), shared_secret.into()));
    }

    pub fn enable_encryption_with_key(&mut self, key: &StreamKey) {
        self.encryptor = Some(Encryptor::new(key.key().into(), key.iv().into()));
    }

    pub fn compression(&self) -> Option<Compression> {
        self.compression
    }

    pub fn deflated_bytes(&self) -> u64 {
        self.deflated
    }

    pub fn encode_packet(&mut self, packet: &[u8], out: &mut Vec<u8>) -> Result<(), FrameError> {
        let start = out.len();
        let deflates = self
            .compression
            .is_some_and(|c| packet.len() >= c.threshold && packet.len() <= MAX_DECOMPRESSED_LEN);
        write_frame(
            packet,
            self.compression,
            &mut self.deflater,
            &mut self.scratch,
            out,
        )?;
        if deflates {
            self.deflated += packet.len() as u64;
        }
        encrypt(&mut self.encryptor, &mut out[start..]);
        Ok(())
    }

    pub fn append_prebuilt(&mut self, frame: &[u8], out: &mut Vec<u8>) {
        let start = out.len();
        out.extend_from_slice(frame);
        encrypt(&mut self.encryptor, &mut out[start..]);
    }
}

#[derive(Default)]
pub struct FrameDecoder {
    buffer: Vec<u8>,
    consumed: usize,
    threshold: Option<usize>,
    decryptor: Option<Decryptor>,
    inflater: Option<Decompress>,
    inflated: u64,
}

impl FrameDecoder {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn set_compression(&mut self, threshold: Option<usize>) {
        self.threshold = threshold;
    }

    pub fn enable_encryption(&mut self, shared_secret: &[u8; 16]) {
        self.decryptor = Some(Decryptor::new(shared_secret.into(), shared_secret.into()));
        decrypt(&mut self.decryptor, &mut self.buffer[self.consumed..]);
    }

    pub fn enable_encryption_with_key(&mut self, key: &StreamKey) {
        self.decryptor = Some(Decryptor::new(key.key().into(), key.iv().into()));
        decrypt(&mut self.decryptor, &mut self.buffer[self.consumed..]);
    }

    pub fn feed(&mut self, data: &[u8]) {
        self.buffer.drain(..self.consumed);
        self.consumed = 0;
        let start = self.buffer.len();
        self.buffer.extend_from_slice(data);
        decrypt(&mut self.decryptor, &mut self.buffer[start..]);
    }

    pub fn threshold(&self) -> Option<usize> {
        self.threshold
    }

    pub fn inflated_bytes(&self) -> u64 {
        self.inflated
    }

    fn take_frame(&mut self) -> Result<Option<(usize, usize, usize)>, FrameError> {
        let available = &self.buffer[self.consumed..];
        let Some((frame_len, prefix_len)) = read_frame_length(available)? else {
            return Ok(None);
        };
        if available.len() - prefix_len < frame_len {
            return Ok(None);
        }
        let begin = self.consumed;
        let start = begin + prefix_len;
        let end = start + frame_len;
        self.consumed = end;
        Ok(Some((begin, start, end)))
    }

    fn unpack(&mut self, start: usize, end: usize) -> Result<Vec<u8>, FrameError> {
        let frame = &self.buffer[start..end];
        match self.threshold {
            None => Ok(frame.to_vec()),
            Some(threshold) => {
                let packet = inflate(frame, threshold, &mut self.inflater)?;
                if frame.first() != Some(&0) {
                    self.inflated += packet.len() as u64;
                }
                Ok(packet)
            }
        }
    }

    pub fn next_packet(&mut self) -> Result<Option<Vec<u8>>, FrameError> {
        let Some((_, start, end)) = self.take_frame()? else {
            return Ok(None);
        };
        self.unpack(start, end).map(Some)
    }

    pub fn next_frame<F: FnMut(i32) -> bool>(
        &mut self,
        mut keep_raw: F,
    ) -> Result<Option<Frame>, FrameError> {
        let Some((begin, start, end)) = self.take_frame()? else {
            return Ok(None);
        };
        let id = peek_packet_id(
            &self.buffer[start..end],
            self.threshold,
            &mut self.inflater,
            &mut self.inflated,
        )?;
        match id {
            Some(packet_id) if keep_raw(packet_id) => Ok(Some(Frame::Raw(RawFrame {
                packet_id,
                wire: self.buffer[begin..end].to_vec(),
            }))),
            _ => self
                .unpack(start, end)
                .map(|packet| Some(Frame::Packet(packet))),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::Protocol;
    use crate::codec::{Decode, Encode, VarInt};

    const KEY: [u8; 16] = [0, 1, 2, 3, 4, 5, 6, 7, 8, 9, 10, 11, 12, 13, 14, 15];

    fn compression(threshold: usize) -> Option<Compression> {
        Some(Compression {
            threshold,
            level: 6,
        })
    }

    fn frame(packet: &[u8], compression: Option<Compression>) -> Vec<u8> {
        let mut out = Vec::new();
        build_frame(packet, compression, &mut out).unwrap();
        out
    }

    fn drain(decoder: &mut FrameDecoder) -> Vec<Vec<u8>> {
        let mut packets = Vec::new();
        while let Some(packet) = decoder.next_packet().unwrap() {
            packets.push(packet);
        }
        packets
    }

    fn sample_packet(len: usize) -> Vec<u8> {
        (0..len).map(|i| (i % 7) as u8).collect()
    }

    #[test]
    fn uncompressed_frame_is_length_prefixed() {
        assert_eq!(
            frame(&[0x00, 0x01, 0x02], None),
            vec![0x03, 0x00, 0x01, 0x02]
        );
        let big = sample_packet(300);
        let built = frame(&big, None);
        assert_eq!(&built[..2], &[0xAC, 0x02]);
        assert_eq!(&built[2..], big.as_slice());
    }

    #[test]
    fn compressed_frame_below_threshold_has_zero_data_length() {
        assert_eq!(
            frame(&[0x05, 0xAA], compression(256)),
            vec![0x03, 0x00, 0x05, 0xAA]
        );
    }

    #[test]
    fn compressed_frame_above_threshold_is_zlib() {
        let packet = sample_packet(300);
        let built = frame(&packet, compression(256));
        let mut input = built.as_slice();
        let frame_len = VarInt::decode(Protocol::V26_3, &mut input).unwrap().0;
        assert_eq!(frame_len as usize, input.len());
        let data_len = VarInt::decode(Protocol::V26_3, &mut input).unwrap().0;
        assert_eq!(data_len, 300);
        assert_eq!(input[0], 0x78);
        assert!(input.len() < packet.len());
        let mut decoder = FrameDecoder::new();
        decoder.set_compression(Some(256));
        decoder.feed(&built);
        assert_eq!(drain(&mut decoder), vec![packet]);
    }

    #[test]
    fn threshold_equal_to_length_compresses() {
        let packet = sample_packet(256);
        let built = frame(&packet, compression(256));
        let prefix = VarInt::decode_partial(&built).unwrap().unwrap().1;
        assert_eq!(&built[prefix..prefix + 2], &[0x80, 0x02]);
    }

    #[test]
    fn decoder_reads_reference_zlib_stream() {
        let mut packet = vec![0x2A];
        packet.extend((0..299).map(|i| (i % 7) as u8));
        let zlib = [
            0x78, 0x9C, 0xD3, 0x62, 0x60, 0x64, 0x62, 0x66, 0x61, 0x65, 0x1B, 0xA5, 0x08, 0x53,
            0x00, 0x3B, 0x67, 0x03, 0xA7,
        ];
        let mut wire = vec![0x15, 0xAC, 0x02];
        wire.extend_from_slice(&zlib);
        let mut decoder = FrameDecoder::new();
        decoder.set_compression(Some(256));
        decoder.feed(&wire);
        assert_eq!(drain(&mut decoder), vec![packet]);
    }

    #[test]
    fn decoder_passes_uncompressed_body_through_when_compression_is_on() {
        let mut decoder = FrameDecoder::new();
        decoder.set_compression(Some(256));
        decoder.feed(&[0x03, 0x00, 0x05, 0xAA]);
        assert_eq!(drain(&mut decoder), vec![vec![0x05, 0xAA]]);
    }

    #[test]
    fn decoder_handles_input_fed_byte_by_byte() {
        let packets = vec![
            vec![0x00],
            sample_packet(200),
            sample_packet(5000),
            vec![0x7F],
        ];
        for compression in [None, compression(64)] {
            let mut wire = Vec::new();
            for packet in &packets {
                build_frame(packet, compression, &mut wire).unwrap();
            }
            let mut decoder = FrameDecoder::new();
            decoder.set_compression(compression.map(|c| c.threshold));
            let mut received = Vec::new();
            for byte in &wire {
                decoder.feed(std::slice::from_ref(byte));
                received.extend(drain(&mut decoder));
            }
            assert_eq!(received, packets);
        }
    }

    #[test]
    fn partial_frame_waits_for_more_bytes() {
        let mut decoder = FrameDecoder::new();
        decoder.feed(&[0x05, 0x00, 0x01]);
        assert!(decoder.next_packet().unwrap().is_none());
        decoder.feed(&[0x02, 0x03, 0x04]);
        assert_eq!(
            decoder.next_packet().unwrap(),
            Some(vec![0x00, 0x01, 0x02, 0x03, 0x04])
        );
        assert!(decoder.next_packet().unwrap().is_none());
    }

    #[test]
    fn encryption_matches_aes_cfb8_reference() {
        let mut encoder = FrameEncoder::new();
        encoder.enable_encryption(&KEY);
        let mut out = Vec::new();
        encoder
            .encode_packet(&[0x00, 0x01, 0x02, 0x03, 0x04], &mut out)
            .unwrap();
        assert_eq!(out, vec![0x0F, 0xB8, 0xAE, 0x4C, 0x7D, 0x30]);
        encoder
            .encode_packet(&[0x01, 0x41, 0x42], &mut out)
            .unwrap();
        assert_eq!(&out[6..], &[0x9A, 0x25, 0x7D, 0x63]);
    }

    #[test]
    fn encrypted_stream_roundtrips() {
        let packets = vec![sample_packet(10), sample_packet(400), sample_packet(3)];
        let mut encoder = FrameEncoder::new();
        encoder.set_compression(compression(128));
        encoder.enable_encryption(&KEY);
        let mut wire = Vec::new();
        let mut plain = Vec::new();
        for packet in &packets {
            encoder.encode_packet(packet, &mut wire).unwrap();
            build_frame(packet, compression(128), &mut plain).unwrap();
        }
        assert_eq!(wire.len(), plain.len());
        assert_ne!(wire, plain);
        let mut decoder = FrameDecoder::new();
        decoder.set_compression(Some(128));
        decoder.enable_encryption(&KEY);
        for chunk in wire.chunks(7) {
            decoder.feed(chunk);
        }
        assert_eq!(drain(&mut decoder), packets);
    }

    #[test]
    fn prebuilt_frame_is_encrypted_like_an_encoded_packet() {
        let packets = vec![sample_packet(50), sample_packet(700)];
        let mut encoding = FrameEncoder::new();
        encoding.set_compression(compression(256));
        encoding.enable_encryption(&KEY);
        let mut prebuilt = FrameEncoder::new();
        prebuilt.set_compression(compression(256));
        prebuilt.enable_encryption(&KEY);
        let mut encoded = Vec::new();
        let mut appended = Vec::new();
        for packet in &packets {
            encoding.encode_packet(packet, &mut encoded).unwrap();
            let shared = frame(packet, compression(256));
            prebuilt.append_prebuilt(&shared, &mut appended);
        }
        assert_eq!(encoded, appended);
    }

    #[test]
    fn prebuilt_frame_without_encryption_is_copied() {
        let shared = frame(&[0x01, 0x02], None);
        let mut encoder = FrameEncoder::new();
        let mut out = vec![0xEE];
        encoder.append_prebuilt(&shared, &mut out);
        assert_eq!(out, vec![0xEE, 0x02, 0x01, 0x02]);
    }

    #[test]
    fn encryption_enabled_mid_buffer_decrypts_pending_bytes() {
        let first = vec![0x02, 0x10];
        let second = sample_packet(40);
        let mut wire = frame(&first, None);
        let mut encoder = FrameEncoder::new();
        encoder.enable_encryption(&KEY);
        encoder.encode_packet(&second, &mut wire).unwrap();
        let mut decoder = FrameDecoder::new();
        decoder.feed(&wire);
        assert_eq!(decoder.next_packet().unwrap(), Some(first));
        decoder.enable_encryption(&KEY);
        assert_eq!(decoder.next_packet().unwrap(), Some(second.clone()));
        let mut more = Vec::new();
        encoder.encode_packet(&second, &mut more).unwrap();
        decoder.feed(&more);
        assert_eq!(drain(&mut decoder), vec![second]);
    }

    #[test]
    fn zero_length_frame_is_rejected() {
        let mut decoder = FrameDecoder::new();
        decoder.feed(&[0x00]);
        assert!(matches!(decoder.next_packet(), Err(FrameError::EmptyFrame)));
    }

    #[test]
    fn frame_length_wider_than_three_bytes_is_rejected() {
        let mut decoder = FrameDecoder::new();
        decoder.feed(&[0x80, 0x80]);
        assert!(decoder.next_packet().unwrap().is_none());
        decoder.feed(&[0x80]);
        assert!(matches!(
            decoder.next_packet(),
            Err(FrameError::LengthTooWide)
        ));
    }

    #[test]
    fn maximum_frame_length_is_accepted() {
        let packet = vec![0x01; MAX_FRAME_LEN];
        let built = frame(&packet, None);
        assert_eq!(&built[..3], &[0xFF, 0xFF, 0x7F]);
        let mut decoder = FrameDecoder::new();
        decoder.feed(&built);
        assert_eq!(
            decoder.next_packet().unwrap().map(|p| p.len()),
            Some(MAX_FRAME_LEN)
        );
    }

    #[test]
    fn oversized_uncompressed_frame_is_rejected() {
        let packet = vec![0x01; MAX_FRAME_LEN + 1];
        let mut out = Vec::new();
        assert!(matches!(
            build_frame(&packet, None, &mut out),
            Err(FrameError::FrameTooLarge(len)) if len == MAX_FRAME_LEN + 1
        ));
        assert!(out.is_empty());
    }

    #[test]
    fn oversized_packet_is_rejected_when_compressing() {
        let packet = vec![0x01; MAX_DECOMPRESSED_LEN + 1];
        let mut out = Vec::new();
        assert!(matches!(
            build_frame(&packet, compression(256), &mut out),
            Err(FrameError::PacketTooLarge(_))
        ));
    }

    #[test]
    fn large_compressible_packet_fits_one_frame() {
        let packet = vec![0x01; MAX_DECOMPRESSED_LEN];
        let built = frame(&packet, compression(256));
        let mut decoder = FrameDecoder::new();
        decoder.set_compression(Some(256));
        decoder.feed(&built);
        assert!(decoder.next_packet().unwrap() == Some(packet));
    }

    #[test]
    fn compressed_size_below_threshold_is_rejected() {
        let mut decoder = FrameDecoder::new();
        decoder.set_compression(Some(256));
        decoder.feed(&[0x03, 0x05, 0x78, 0x9C]);
        assert!(matches!(
            decoder.next_packet(),
            Err(FrameError::BelowThreshold {
                size: 5,
                threshold: 256
            })
        ));
    }

    #[test]
    fn negative_data_length_is_rejected() {
        let mut decoder = FrameDecoder::new();
        decoder.set_compression(Some(0));
        decoder.feed(&[0x05, 0xFF, 0xFF, 0xFF, 0xFF, 0x0F]);
        assert!(matches!(
            decoder.next_packet(),
            Err(FrameError::BelowThreshold { size: -1, .. })
        ));
    }

    #[test]
    fn compressed_size_above_protocol_maximum_is_rejected() {
        let mut wire = Vec::new();
        let mut body = Vec::new();
        VarInt((MAX_DECOMPRESSED_LEN + 1) as i32).encode(Protocol::V26_3, &mut body);
        body.extend_from_slice(&[0x78, 0x9C]);
        wire.push(body.len() as u8);
        wire.extend_from_slice(&body);
        let mut decoder = FrameDecoder::new();
        decoder.set_compression(Some(256));
        decoder.feed(&wire);
        assert!(matches!(
            decoder.next_packet(),
            Err(FrameError::DecompressedTooLarge(_))
        ));
    }

    #[test]
    fn declared_size_larger_than_inflated_data_is_rejected() {
        let packet = sample_packet(300);
        let built = frame(&packet, compression(256));
        let prefix = VarInt::decode_partial(&built).unwrap().unwrap().1;
        let mut tampered = built.clone();
        tampered[prefix] = 0xAD;
        let mut decoder = FrameDecoder::new();
        decoder.set_compression(Some(256));
        decoder.feed(&tampered);
        assert!(matches!(
            decoder.next_packet(),
            Err(FrameError::DecompressedLengthMismatch {
                expected: 301,
                actual: 300
            })
        ));
    }

    #[test]
    fn corrupt_zlib_stream_is_rejected() {
        let mut decoder = FrameDecoder::new();
        decoder.set_compression(Some(1));
        decoder.feed(&[0x05, 0x0A, 0x00, 0x01, 0x02, 0x03]);
        assert!(matches!(
            decoder.next_packet(),
            Err(FrameError::Decompress(_))
        ));
    }

    #[test]
    fn compression_can_be_switched_off_again() {
        let mut encoder = FrameEncoder::new();
        encoder.set_compression(compression(0));
        let mut out = Vec::new();
        encoder.encode_packet(&[0x01], &mut out).unwrap();
        encoder.set_compression(None);
        encoder.encode_packet(&[0x01], &mut out).unwrap();
        assert_eq!(&out[out.len() - 2..], &[0x01, 0x01]);
        let mut decoder = FrameDecoder::new();
        decoder.set_compression(Some(0));
        decoder.feed(&out);
        assert_eq!(decoder.next_packet().unwrap(), Some(vec![0x01]));
        decoder.set_compression(None);
        assert_eq!(decoder.next_packet().unwrap(), Some(vec![0x01]));
    }

    proptest::proptest! {
        #[test]
        fn frames_roundtrip_through_any_chunking(
            packets in proptest::collection::vec(proptest::collection::vec(proptest::num::u8::ANY, 1..1500), 1..8),
            threshold in proptest::option::of(0usize..600),
            encrypted in proptest::bool::ANY,
            chunk in 1usize..97,
        ) {
            let mut encoder = FrameEncoder::new();
            encoder.set_compression(threshold.map(|threshold| Compression { threshold, level: 6 }));
            let mut decoder = FrameDecoder::new();
            decoder.set_compression(threshold);
            if encrypted {
                encoder.enable_encryption(&KEY);
                decoder.enable_encryption(&KEY);
            }
            let mut wire = Vec::new();
            for packet in &packets {
                encoder.encode_packet(packet, &mut wire).unwrap();
            }
            let mut received = Vec::new();
            for piece in wire.chunks(chunk) {
                decoder.feed(piece);
                received.extend(drain(&mut decoder));
            }
            proptest::prop_assert_eq!(received, packets);
        }
    }

    proptest::proptest! {
        #[test]
        fn reused_deflate_state_matches_a_fresh_state(
            packets in proptest::collection::vec(proptest::collection::vec(proptest::num::u8::ANY, 0..3000), 1..6),
            threshold in 0usize..600,
            level in 0u32..=9,
        ) {
            let compression = Some(Compression { threshold, level });
            for packet in &packets {
                let mut reused = Vec::new();
                build_frame(packet, compression, &mut reused).unwrap();
                let mut fresh = Vec::new();
                write_frame(packet, compression, &mut Deflater::default(), &mut Vec::new(), &mut fresh).unwrap();
                proptest::prop_assert_eq!(&reused, &fresh);
                let mut decoder = FrameDecoder::new();
                decoder.set_compression(Some(threshold));
                decoder.feed(&reused);
                proptest::prop_assert_eq!(drain(&mut decoder), vec![packet.clone()]);
            }
        }
    }

    #[test]
    fn reused_state_is_independent_across_calls_and_levels() {
        let big = sample_packet(5000);
        let other = vec![9u8; 4000];
        for level in [1, 6, 9, 6] {
            let compression = Some(Compression {
                threshold: 256,
                level,
            });
            for packet in [&big, &other, &big] {
                let mut reused = Vec::new();
                build_frame(packet, compression, &mut reused).unwrap();
                let mut fresh = Vec::new();
                write_frame(
                    packet,
                    compression,
                    &mut Deflater::default(),
                    &mut Vec::new(),
                    &mut fresh,
                )
                .unwrap();
                assert_eq!(reused, fresh);
            }
        }
    }

    fn packet_with_id(id: u8, len: usize) -> Vec<u8> {
        let mut packet = vec![id];
        packet.extend((1..len).map(|i| (i % 7) as u8));
        packet
    }

    fn decoder(threshold: Option<usize>, wire: &[u8]) -> FrameDecoder {
        let mut decoder = FrameDecoder::new();
        decoder.set_compression(threshold);
        decoder.feed(wire);
        decoder
    }

    #[test]
    fn raw_frame_of_a_large_compressed_packet_is_relayed_with_a_five_byte_inflate() {
        let packet = packet_with_id(46, 40_000);
        let wire = frame(&packet, compression(256));
        let mut decoder = decoder(Some(256), &wire);
        let Some(Frame::Raw(raw)) = decoder.next_frame(|_| true).unwrap() else {
            panic!("expected a raw frame");
        };
        assert_eq!(raw.packet_id, 46);
        assert_eq!(raw.wire, wire);
        assert!(decoder.inflated_bytes() <= 5);
        assert!(decoder.next_frame(|_| true).unwrap().is_none());
    }

    #[test]
    fn declined_frames_match_next_packet_on_mixed_input() {
        for threshold in [None, Some(256)] {
            let compression = threshold.map(|threshold| Compression {
                threshold,
                level: 6,
            });
            let mut wire = Vec::new();
            for packet in [
                packet_with_id(1, 10),
                packet_with_id(2, 5000),
                packet_with_id(3, 256),
                packet_with_id(4, 255),
            ] {
                build_frame(&packet, compression, &mut wire).unwrap();
            }
            let mut expected = decoder(threshold, &wire);
            let mut actual = decoder(threshold, &wire);
            while let Some(packet) = expected.next_packet().unwrap() {
                assert_eq!(
                    actual.next_frame(|_| false).unwrap(),
                    Some(Frame::Packet(packet))
                );
            }
            assert!(actual.next_frame(|_| false).unwrap().is_none());
            assert!(actual.inflated_bytes() >= expected.inflated_bytes());
            assert!(actual.inflated_bytes() <= expected.inflated_bytes() + 20);
        }
    }

    #[test]
    fn uncompressed_and_zero_data_length_frames_are_raw_without_inflating() {
        let small = packet_with_id(9, 20);
        let wire = frame(&small, compression(256));
        let mut with_threshold = decoder(Some(256), &wire);
        assert_eq!(
            with_threshold.next_frame(|_| true).unwrap(),
            Some(Frame::Raw(RawFrame { packet_id: 9, wire }))
        );
        assert_eq!(with_threshold.inflated_bytes(), 0);
        let wire = frame(&small, None);
        let mut plain = decoder(None, &wire);
        assert_eq!(
            plain.next_frame(|_| true).unwrap(),
            Some(Frame::Raw(RawFrame { packet_id: 9, wire }))
        );
        assert_eq!(plain.inflated_bytes(), 0);
    }

    #[test]
    fn raw_path_rejects_the_same_malformed_frames_as_next_packet() {
        let mut oversized = Vec::new();
        let mut body = Vec::new();
        VarInt((MAX_DECOMPRESSED_LEN + 1) as i32).encode(Protocol::V26_3, &mut body);
        body.extend_from_slice(&[0x78, 0x9C]);
        oversized.push(body.len() as u8);
        oversized.extend_from_slice(&body);
        let inputs: [(&[u8], Option<usize>); 4] = [
            (&[0x03, 0x05, 0x78, 0x9C], Some(256)),
            (&oversized, Some(256)),
            (&[0x00], Some(256)),
            (&[0x80, 0x80, 0x80], Some(256)),
        ];
        for (wire, threshold) in inputs {
            let expected = decoder(threshold, wire).next_packet().unwrap_err();
            let actual = decoder(threshold, wire).next_frame(|_| true).unwrap_err();
            assert_eq!(actual.to_string(), expected.to_string());
            assert_eq!(
                std::mem::discriminant(&actual),
                std::mem::discriminant(&expected)
            );
        }
    }

    #[test]
    fn raw_frame_is_relayed_through_an_encrypted_encoder_without_deflating() {
        let packet = packet_with_id(46, 5000);
        let wire = frame(&packet, compression(256));
        let mut source = decoder(Some(256), &wire);
        let Some(Frame::Raw(raw)) = source.next_frame(|_| true).unwrap() else {
            panic!("expected a raw frame");
        };
        let mut encoder = FrameEncoder::new();
        encoder.set_compression(compression(256));
        encoder.enable_encryption(&KEY);
        let mut out = Vec::new();
        encoder.append_prebuilt(&raw.wire, &mut out);
        assert_eq!(encoder.deflated_bytes(), 0);
        assert_eq!(encoder.compression(), compression(256));
        let mut client = FrameDecoder::new();
        client.set_compression(Some(256));
        client.enable_encryption(&KEY);
        client.feed(&out);
        assert_eq!(drain(&mut client), vec![packet]);
        encoder
            .encode_packet(&sample_packet(300), &mut Vec::new())
            .unwrap();
        assert_eq!(encoder.deflated_bytes(), 300);
        encoder
            .encode_packet(&sample_packet(10), &mut Vec::new())
            .unwrap();
        assert_eq!(encoder.deflated_bytes(), 300);
    }

    #[test]
    fn predicate_declining_the_id_or_unreadable_id_yields_a_full_packet() {
        let packet = packet_with_id(46, 5000);
        let wire = frame(&packet, compression(256));
        let mut seen = Vec::new();
        let mut first = decoder(Some(256), &wire);
        let got = first
            .next_frame(|id| {
                seen.push(id);
                false
            })
            .unwrap();
        assert_eq!(got, Some(Frame::Packet(packet)));
        assert_eq!(seen, vec![46]);
        let empty = frame(&[], compression(256));
        assert_eq!(
            decoder(Some(256), &empty).next_frame(|_| true).unwrap(),
            Some(Frame::Packet(Vec::new()))
        );
        let unreadable = frame(&[0x80], None);
        assert_eq!(
            decoder(None, &unreadable).next_frame(|_| true).unwrap(),
            Some(Frame::Packet(vec![0x80]))
        );
    }

    proptest::proptest! {
        #[test]
        fn next_frame_agrees_with_next_packet_and_raw_frames_relay(
            packets in proptest::collection::vec(proptest::collection::vec(proptest::num::u8::ANY, 1..1500), 1..8),
            threshold in proptest::option::of(0usize..600),
        ) {
            let compression = threshold.map(|threshold| Compression { threshold, level: 6 });
            let mut wire = Vec::new();
            for packet in &packets {
                build_frame(packet, compression, &mut wire).unwrap();
            }
            let mut by_packet = decoder(threshold, &wire);
            let mut declined = decoder(threshold, &wire);
            while let Some(packet) = by_packet.next_packet().unwrap() {
                proptest::prop_assert_eq!(
                    declined.next_frame(|_| false).unwrap(),
                    Some(Frame::Packet(packet))
                );
            }
            let mut source = decoder(threshold, &wire);
            let mut encoder = FrameEncoder::new();
            encoder.set_compression(compression);
            let mut relayed = Vec::new();
            while let Some(next) = source.next_frame(|_| true).unwrap() {
                match next {
                    Frame::Raw(raw) => encoder.append_prebuilt(&raw.wire, &mut relayed),
                    Frame::Packet(packet) => encoder.encode_packet(&packet, &mut relayed).unwrap(),
                }
            }
            let mut reader = decoder(threshold, &relayed);
            proptest::prop_assert_eq!(drain(&mut reader), packets);
        }
    }
}
