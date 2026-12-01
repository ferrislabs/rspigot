use std::net::{IpAddr, Ipv4Addr, Ipv6Addr, SocketAddr};

use tokio::io::AsyncReadExt;
use tokio::net::TcpStream;

use crate::ProxyError;

const V1_PREFIX: &[u8] = b"PROXY ";
const V1_MAX: usize = 107;
const V2_SIGNATURE: [u8; 12] = [
    0x0D, 0x0A, 0x0D, 0x0A, 0x00, 0x0D, 0x0A, 0x51, 0x55, 0x49, 0x54, 0x0A,
];
const V2_FIXED: usize = 16;
const V2_TCP4: u8 = 0x11;
const V2_TCP6: u8 = 0x21;
const V2_PROXY: u8 = 0x21;
const V2_LOCAL: u8 = 0x20;
const V2_TCP4_LEN: usize = 12;
const V2_TCP6_LEN: usize = 36;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Header {
    Proxied(SocketAddr),
    Local,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Parsed {
    Incomplete,
    Done { header: Header, consumed: usize },
    Invalid,
}

pub(crate) fn parse(buffer: &[u8]) -> Parsed {
    if buffer.starts_with(V1_PREFIX) {
        return parse_v1(buffer);
    }
    if buffer.starts_with(&V2_SIGNATURE) {
        return parse_v2(buffer);
    }
    if V1_PREFIX.starts_with(buffer) || V2_SIGNATURE.starts_with(buffer) {
        return Parsed::Incomplete;
    }
    Parsed::Invalid
}

fn parse_v1(buffer: &[u8]) -> Parsed {
    let window = &buffer[..buffer.len().min(V1_MAX)];
    let Some(end) = window.windows(2).position(|pair| pair == b"\r\n") else {
        return if buffer.len() >= V1_MAX {
            Parsed::Invalid
        } else {
            Parsed::Incomplete
        };
    };
    let consumed = end + 2;
    let Ok(line) = std::str::from_utf8(&buffer[V1_PREFIX.len()..end]) else {
        return Parsed::Invalid;
    };
    let mut fields = line.split(' ');
    let header = match fields.next() {
        Some("UNKNOWN") => Some(Header::Local),
        Some(family @ ("TCP4" | "TCP6")) => {
            let rest: Vec<&str> = fields.collect();
            v1_addresses(family == "TCP4", &rest).map(Header::Proxied)
        }
        _ => None,
    };
    match header {
        Some(header) => Parsed::Done { header, consumed },
        None => Parsed::Invalid,
    }
}

fn v1_addresses(v4: bool, fields: &[&str]) -> Option<SocketAddr> {
    let [source, destination, source_port, destination_port] = fields else {
        return None;
    };
    let source: IpAddr = source.parse().ok()?;
    let destination: IpAddr = destination.parse().ok()?;
    if source.is_ipv4() != v4 || destination.is_ipv4() != v4 {
        return None;
    }
    let port: u16 = source_port.parse().ok()?;
    destination_port.parse::<u16>().ok()?;
    Some(SocketAddr::new(source, port))
}

fn parse_v2(buffer: &[u8]) -> Parsed {
    if buffer.len() < V2_FIXED {
        return Parsed::Incomplete;
    }
    let length = usize::from(u16::from_be_bytes([buffer[14], buffer[15]]));
    let consumed = V2_FIXED + length;
    if buffer.len() < consumed {
        return Parsed::Incomplete;
    }
    let body = &buffer[V2_FIXED..consumed];
    let header = match (buffer[12], buffer[13]) {
        (V2_LOCAL, _) => Header::Local,
        (V2_PROXY, V2_TCP4) if body.len() >= V2_TCP4_LEN => {
            let source = Ipv4Addr::new(body[0], body[1], body[2], body[3]);
            let port = u16::from_be_bytes([body[8], body[9]]);
            Header::Proxied(SocketAddr::new(IpAddr::V4(source), port))
        }
        (V2_PROXY, V2_TCP6) if body.len() >= V2_TCP6_LEN => {
            let mut octets = [0u8; 16];
            octets.copy_from_slice(&body[..16]);
            let port = u16::from_be_bytes([body[32], body[33]]);
            Header::Proxied(SocketAddr::new(IpAddr::V6(Ipv6Addr::from(octets)), port))
        }
        (V2_PROXY, V2_TCP4 | V2_TCP6) => return Parsed::Invalid,
        (V2_PROXY, _) => Header::Local,
        _ => return Parsed::Invalid,
    };
    Parsed::Done { header, consumed }
}

pub(crate) async fn read_header(
    stream: &mut TcpStream,
    peer: SocketAddr,
) -> Result<(SocketAddr, Vec<u8>), ProxyError> {
    let mut buffer = Vec::with_capacity(256);
    let mut chunk = [0u8; 512];
    loop {
        match parse(&buffer) {
            Parsed::Done { header, consumed } => {
                let address = match header {
                    Header::Proxied(address) => address,
                    Header::Local => peer,
                };
                return Ok((address, buffer.split_off(consumed)));
            }
            Parsed::Invalid => {
                return Err(ProxyError::Rejected("invalid PROXY header".to_owned()));
            }
            Parsed::Incomplete => {}
        }
        let read = stream.read(&mut chunk).await?;
        if read == 0 {
            return Err(ProxyError::Closed);
        }
        buffer.extend_from_slice(&chunk[..read]);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn v2(command: u8, family: u8, body: &[u8]) -> Vec<u8> {
        let mut out = V2_SIGNATURE.to_vec();
        out.push(command);
        out.push(family);
        out.extend_from_slice(&u16::try_from(body.len()).unwrap().to_be_bytes());
        out.extend_from_slice(body);
        out
    }

    #[test]
    fn a_v1_tcp4_line_gives_the_source_and_leaves_the_rest() {
        let mut buffer = b"PROXY TCP4 203.0.113.7 10.0.0.1 5555 25565\r\n".to_vec();
        let consumed = buffer.len();
        buffer.extend_from_slice(&[1, 2, 3]);
        assert_eq!(
            parse(&buffer),
            Parsed::Done {
                header: Header::Proxied("203.0.113.7:5555".parse().unwrap()),
                consumed,
            }
        );
    }

    #[test]
    fn a_v1_tcp6_line_gives_the_source() {
        let buffer = b"PROXY TCP6 2001:db8::1 2001:db8::2 5555 25565\r\n";
        assert_eq!(
            parse(buffer),
            Parsed::Done {
                header: Header::Proxied("[2001:db8::1]:5555".parse().unwrap()),
                consumed: buffer.len(),
            }
        );
    }

    #[test]
    fn a_v1_unknown_line_is_local() {
        let buffer = b"PROXY UNKNOWN\r\n";
        assert_eq!(
            parse(buffer),
            Parsed::Done {
                header: Header::Local,
                consumed: buffer.len(),
            }
        );
    }

    #[test]
    fn a_v1_line_with_a_family_mismatch_or_missing_fields_is_invalid() {
        assert_eq!(
            parse(b"PROXY TCP4 2001:db8::1 2001:db8::2 1 2\r\n"),
            Parsed::Invalid
        );
        assert_eq!(parse(b"PROXY TCP4 1.2.3.4 5.6.7.8 1\r\n"), Parsed::Invalid);
        assert_eq!(parse(b"PROXY BOGUS\r\n"), Parsed::Invalid);
    }

    #[test]
    fn a_v1_line_without_a_terminator_is_incomplete_until_the_cap() {
        assert_eq!(parse(b"PROXY TCP4 1.2.3.4"), Parsed::Incomplete);
        let mut long = b"PROXY TCP4 ".to_vec();
        long.extend(std::iter::repeat_n(b'1', V1_MAX));
        assert_eq!(parse(&long), Parsed::Invalid);
    }

    #[test]
    fn a_v2_tcp4_header_gives_the_source() {
        let mut body = vec![203, 0, 113, 9, 10, 0, 0, 1];
        body.extend_from_slice(&4444u16.to_be_bytes());
        body.extend_from_slice(&25565u16.to_be_bytes());
        let mut buffer = v2(V2_PROXY, V2_TCP4, &body);
        let consumed = buffer.len();
        buffer.push(9);
        assert_eq!(
            parse(&buffer),
            Parsed::Done {
                header: Header::Proxied("203.0.113.9:4444".parse().unwrap()),
                consumed,
            }
        );
    }

    #[test]
    fn a_v2_tcp6_header_gives_the_source() {
        let source: Ipv6Addr = "2001:db8::5".parse().unwrap();
        let mut body = source.octets().to_vec();
        body.extend_from_slice(&Ipv6Addr::LOCALHOST.octets());
        body.extend_from_slice(&6666u16.to_be_bytes());
        body.extend_from_slice(&25565u16.to_be_bytes());
        let buffer = v2(V2_PROXY, V2_TCP6, &body);
        assert_eq!(
            parse(&buffer),
            Parsed::Done {
                header: Header::Proxied("[2001:db8::5]:6666".parse().unwrap()),
                consumed: buffer.len(),
            }
        );
    }

    #[test]
    fn a_v2_local_command_is_local_and_skips_its_tlvs() {
        let buffer = v2(V2_LOCAL, 0x00, &[1, 2, 3, 4, 5]);
        assert_eq!(
            parse(&buffer),
            Parsed::Done {
                header: Header::Local,
                consumed: buffer.len(),
            }
        );
    }

    #[test]
    fn a_v2_unsupported_family_is_local() {
        let buffer = v2(V2_PROXY, 0x31, &[0; 4]);
        assert_eq!(
            parse(&buffer),
            Parsed::Done {
                header: Header::Local,
                consumed: buffer.len(),
            }
        );
    }

    #[test]
    fn a_truncated_v2_header_is_incomplete_and_a_short_body_invalid() {
        let full = v2(V2_PROXY, V2_TCP4, &[0; 12]);
        assert_eq!(parse(&full[..10]), Parsed::Incomplete);
        assert_eq!(parse(&full[..full.len() - 1]), Parsed::Incomplete);
        assert_eq!(parse(&v2(V2_PROXY, V2_TCP4, &[0; 4])), Parsed::Invalid);
        assert_eq!(parse(&v2(0x11, V2_TCP4, &[0; 12])), Parsed::Invalid);
    }

    #[test]
    fn minecraft_bytes_are_invalid_and_a_prefix_is_incomplete() {
        assert_eq!(parse(&[0x10, 0x00, 0xFF]), Parsed::Invalid);
        assert_eq!(parse(b"PRO"), Parsed::Incomplete);
        assert_eq!(parse(&V2_SIGNATURE[..5]), Parsed::Incomplete);
        assert_eq!(parse(&[]), Parsed::Incomplete);
    }
}
