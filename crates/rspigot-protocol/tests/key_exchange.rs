use std::collections::HashMap;

use rspigot_protocol::Protocol;
use rspigot_protocol::crypto::{CryptoError, KeyExchange, SessionKeys, Side, StreamKey};
use rspigot_protocol::frame::{FrameDecoder, FrameEncoder};

const VECTORS: &str = include_str!("data/key_exchange_vectors.txt");
const SERVER_NAME: &str = "server";

type Vector = HashMap<&'static str, &'static str>;

fn vectors() -> Vec<Vector> {
    let vectors: Vec<Vector> = VECTORS
        .split("[vector ")
        .skip(1)
        .map(|block| {
            block
                .lines()
                .filter_map(|line| line.split_once(" = "))
                .collect()
        })
        .collect();
    assert_eq!(vectors.len(), 4);
    vectors
}

fn bytes(hex: &str) -> Vec<u8> {
    (0..hex.len())
        .step_by(2)
        .map(|at| u8::from_str_radix(&hex[at..at + 2], 16).unwrap())
        .collect()
}

fn exchange(vector: &Vector, side: Side) -> KeyExchange {
    let (name, private) = match side {
        Side::Server => (SERVER_NAME, "server_private"),
        Side::Client => (vector["name"], "client_private"),
    };
    KeyExchange::new(
        side,
        Protocol::from_number(vector["protocol"].parse().unwrap()).unwrap(),
        vector["salt"].parse().unwrap(),
        name,
        bytes(vector[private]).try_into().unwrap(),
        vector["authenticate"].parse().unwrap(),
    )
}

fn both_sides(vector: &Vector) -> (SessionKeys, SessionKeys) {
    let server = exchange(vector, Side::Server);
    let client = exchange(vector, Side::Client);
    (
        server
            .session_keys(&client.public_der(), vector["name"])
            .unwrap(),
        client
            .session_keys(&server.public_der(), SERVER_NAME)
            .unwrap(),
    )
}

fn assert_stream(plain: &[u8], cipher: &[u8], writing: &StreamKey, reading: &StreamKey) {
    let mut encoder = FrameEncoder::new();
    encoder.enable_encryption_with_key(writing);
    let mut wire = Vec::new();
    encoder.append_prebuilt(plain, &mut wire);
    assert_eq!(wire, cipher);

    let length = usize::from(plain[0]);
    let filler = vec![0u8; length + 1 - plain.len()];
    encoder.append_prebuilt(&filler, &mut wire);
    let mut decoder = FrameDecoder::new();
    decoder.enable_encryption_with_key(reading);
    decoder.feed(&wire);
    assert_eq!(
        decoder.next_packet().unwrap(),
        Some([&plain[1..], &filler].concat())
    );
}

#[test]
fn mv_11_both_sides_agree_with_the_mojang_vectors() {
    for vector in vectors() {
        for (side, der) in [
            (Side::Server, "server_public_der"),
            (Side::Client, "client_public_der"),
        ] {
            assert_eq!(
                exchange(&vector, side).public_der().to_vec(),
                bytes(vector[der])
            );
        }
        let (server, client) = both_sides(&vector);
        for keys in [&server, &client] {
            assert_eq!(keys.integrity().to_vec(), bytes(vector["integrity"]));
            assert_eq!(keys.session_id(), vector["session_id"]);
        }
        let plain = bytes(vector["plain"]);
        assert_stream(
            &plain,
            &bytes(vector["cipher_server_to_client"]),
            server.outgoing(),
            client.incoming(),
        );
        assert_stream(
            &plain,
            &bytes(vector["cipher_client_to_server"]),
            client.outgoing(),
            server.incoming(),
        );
    }
}

#[test]
fn a_wrong_signature_is_refused() {
    for vector in vectors() {
        let (server, _) = both_sides(&vector);
        let right = bytes(vector["integrity"]);
        assert!(server.verify_integrity(&right).is_ok());
        let mut flipped = right.clone();
        flipped[31] ^= 1;
        for wrong in [flipped.as_slice(), &[], &right[..31]] {
            assert!(matches!(
                server.verify_integrity(wrong),
                Err(CryptoError::IntegrityMismatch)
            ));
        }
    }
}

fn assert_refused(peer_public_der: &[u8]) {
    let vector = &vectors()[0];
    assert!(matches!(
        exchange(vector, Side::Server).session_keys(peer_public_der, vector["name"]),
        Err(CryptoError::InvalidPeerKey)
    ));
}

#[test]
fn a_malformed_public_key_is_refused() {
    let right = bytes(vectors()[0]["client_public_der"]);
    assert_refused(&right[..43]);
    assert_refused(&[right.as_slice(), &[0]].concat());
    let mut prefix = right;
    prefix[8] ^= 1;
    assert_refused(&prefix);
}

#[test]
fn a_small_order_public_key_is_refused() {
    let mut der = bytes(vectors()[0]["client_public_der"]);
    der[12..].fill(0);
    assert_refused(&der);
}
