use std::time::Duration;

use rspigot_protocol::common::{Disconnect, Transfer};
use rspigot_protocol::crypto::StreamKey;
use rspigot_protocol::frame::{Compression, Frame, FrameDecoder, FrameEncoder};
use rspigot_protocol::types::Text;
use rspigot_protocol::{Packet, Protocol, write_packet, write_packet_with_id};
use rspigot_proxy_core::Phase;
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::net::TcpStream;
use tokio::net::tcp::{OwnedReadHalf, OwnedWriteHalf};

use crate::{ProxyError, wire_id};

const READ_CHUNK: usize = 16 * 1024;

pub struct Reader {
    half: OwnedReadHalf,
    decoder: FrameDecoder,
    chunk: Box<[u8]>,
}

pub struct Writer {
    half: OwnedWriteHalf,
    encoder: FrameEncoder,
    out: Vec<u8>,
    scratch: Vec<u8>,
    write_timeout: Option<Duration>,
    protocol: Protocol,
}

pub fn split(stream: TcpStream, protocol: Protocol) -> (Reader, Writer) {
    let _ = stream.set_nodelay(true);
    let (read, write) = stream.into_split();
    (
        Reader {
            half: read,
            decoder: FrameDecoder::new(),
            chunk: vec![0; READ_CHUNK].into_boxed_slice(),
        },
        Writer {
            half: write,
            encoder: FrameEncoder::new(),
            out: Vec::with_capacity(READ_CHUNK),
            scratch: Vec::new(),
            write_timeout: None,
            protocol,
        },
    )
}

impl Reader {
    pub fn prefill(&mut self, bytes: &[u8]) {
        self.decoder.feed(bytes);
    }

    pub async fn next(&mut self) -> Result<Vec<u8>, ProxyError> {
        loop {
            if let Some(packet) = self.decoder.next_packet()? {
                return Ok(packet);
            }
            let read = self.half.read(&mut self.chunk).await?;
            if read == 0 {
                return Err(ProxyError::Closed);
            }
            self.decoder.feed(&self.chunk[..read]);
        }
    }

    pub async fn next_frame(
        &mut self,
        mut keep_raw: impl FnMut(i32) -> bool,
    ) -> Result<Frame, ProxyError> {
        loop {
            if let Some(frame) = self.decoder.next_frame(&mut keep_raw)? {
                return Ok(frame);
            }
            let read = self.half.read(&mut self.chunk).await?;
            if read == 0 {
                return Err(ProxyError::Closed);
            }
            self.decoder.feed(&self.chunk[..read]);
        }
    }

    pub fn ready_frame(
        &mut self,
        keep_raw: impl FnMut(i32) -> bool,
    ) -> Result<Option<Frame>, ProxyError> {
        Ok(self.decoder.next_frame(keep_raw)?)
    }

    pub fn threshold(&self) -> Option<usize> {
        self.decoder.threshold()
    }

    pub fn ready(&mut self) -> Result<Option<Vec<u8>>, ProxyError> {
        Ok(self.decoder.next_packet()?)
    }

    pub fn set_compression(&mut self, threshold: Option<usize>) {
        self.decoder.set_compression(threshold);
    }

    pub fn enable_encryption(&mut self, secret: &[u8; 16]) {
        self.decoder.enable_encryption(secret);
    }

    pub fn enable_encryption_with_key(&mut self, key: &StreamKey) {
        self.decoder.enable_encryption_with_key(key);
    }
}

impl Writer {
    pub fn protocol(&self) -> Protocol {
        self.protocol
    }

    pub fn set_protocol(&mut self, protocol: Protocol) {
        self.protocol = protocol;
    }

    pub fn queue(&mut self, packet: &[u8]) -> Result<(), ProxyError> {
        self.encoder.encode_packet(packet, &mut self.out)?;
        Ok(())
    }

    pub fn queue_raw(&mut self, wire: &[u8]) {
        self.encoder.append_prebuilt(wire, &mut self.out);
    }

    pub fn threshold(&self) -> Option<usize> {
        self.encoder.compression().map(|c| c.threshold)
    }

    pub fn deflated_bytes(&self) -> u64 {
        self.encoder.deflated_bytes()
    }

    pub fn queue_packet<P: Packet>(&mut self, packet: &P) -> Result<(), ProxyError> {
        self.scratch.clear();
        write_packet(self.protocol, packet, &mut self.scratch)?;
        self.encoder.encode_packet(&self.scratch, &mut self.out)?;
        Ok(())
    }

    pub async fn flush(&mut self) -> Result<(), ProxyError> {
        if !self.out.is_empty() {
            match self.write_timeout {
                Some(limit) => tokio::time::timeout(limit, self.half.write_all(&self.out))
                    .await
                    .map_err(|_| ProxyError::Timeout)??,
                None => self.half.write_all(&self.out).await?,
            }
            self.out.clear();
        }
        Ok(())
    }

    pub async fn send<P: Packet>(&mut self, packet: &P) -> Result<(), ProxyError> {
        self.queue_packet(packet)?;
        self.flush().await
    }

    pub async fn send_disconnect(&mut self, phase: Phase, reason: &Text) -> Result<(), ProxyError> {
        self.scratch.clear();
        write_packet_with_id(
            self.protocol,
            wire_id(self.protocol, phase.disconnect_kind())?,
            &Disconnect {
                reason: reason.clone(),
            },
            &mut self.scratch,
        );
        self.encoder.encode_packet(&self.scratch, &mut self.out)?;
        self.flush().await
    }

    pub async fn send_transfer(
        &mut self,
        phase: Phase,
        host: &str,
        port: u16,
    ) -> Result<(), ProxyError> {
        self.scratch.clear();
        write_packet_with_id(
            self.protocol,
            wire_id(self.protocol, phase.transfer_kind())?,
            &Transfer {
                host: host.to_owned(),
                port: i32::from(port),
            },
            &mut self.scratch,
        );
        self.encoder.encode_packet(&self.scratch, &mut self.out)?;
        self.flush().await
    }

    pub fn set_write_timeout(&mut self, limit: Option<Duration>) {
        self.write_timeout = limit;
    }

    pub fn set_compression(&mut self, compression: Option<Compression>) {
        self.encoder.set_compression(compression);
    }

    pub fn enable_encryption(&mut self, secret: &[u8; 16]) {
        self.encoder.enable_encryption(secret);
    }

    pub fn enable_encryption_with_key(&mut self, key: &StreamKey) {
        self.encoder.enable_encryption_with_key(key);
    }
}
