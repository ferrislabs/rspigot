use hkdf::Hkdf;
use hmac::digest::Key;
use hmac::{Hmac, Mac};
use rsa::pkcs8::EncodePublicKey;
use rsa::rand_core::OsRng;
use rsa::{Pkcs1v15Encrypt, RsaPrivateKey};
use sha1::{Digest, Sha1};
use sha2::Sha256;
use x25519_dalek::{PublicKey, SharedSecret, StaticSecret};

use crate::Protocol;

const RSA_BITS: usize = 1024;

pub const X25519_PUBLIC_DER_LENGTH: usize = 44;
const X25519_DER_PREFIX: [u8; 12] = [
    0x30, 0x2A, 0x30, 0x05, 0x06, 0x03, 0x2B, 0x65, 0x6E, 0x03, 0x21, 0x00,
];
const SALT_SUFFIX: [i64; 3] = [
    3_195_254_534_265_565_831,
    8_302_438_179_253_405_948,
    6_794_457_759_077_931_664,
];
const DIGEST_SEPARATOR: &[u8] = b"+";
const AUTHENTICATION_REQUESTED: u8 = 0x01;
const AUTHENTICATION_SKIPPED: u8 = 0x02;
const AES_KEY_LENGTH: usize = 16;
const AES_IV_LENGTH: usize = 16;
const MAC_KEY_LENGTH: usize = 32;
const SESSION_ID_BYTES: usize = 25;
const BASE32_HEX: &[u8; 32] = b"0123456789ABCDEFGHIJKLMNOPQRSTUV";
const BASE32_BITS: u32 = 5;

type HmacSha256 = Hmac<Sha256>;

#[derive(Debug, thiserror::Error)]
pub enum CryptoError {
    #[error("rsa: {0}")]
    Rsa(#[from] rsa::Error),
    #[error("public key encoding: {0}")]
    PublicKeyEncoding(#[from] rsa::pkcs8::spki::Error),
    #[error("invalid X25519 peer public key")]
    InvalidPeerKey,
    #[error("integrity digest differs")]
    IntegrityMismatch,
    #[error("key derivation: {0}")]
    KeyDerivation(hkdf::InvalidLength),
}

pub struct ServerKey {
    private: RsaPrivateKey,
    public_der: Vec<u8>,
}

impl ServerKey {
    pub fn generate() -> Result<Self, CryptoError> {
        let private = RsaPrivateKey::new(&mut OsRng, RSA_BITS)?;
        let public_der = private.to_public_key().to_public_key_der()?.into_vec();
        Ok(Self {
            private,
            public_der,
        })
    }

    pub fn public_der(&self) -> &[u8] {
        &self.public_der
    }

    pub fn decrypt(&self, data: &[u8]) -> Result<Vec<u8>, CryptoError> {
        Ok(self.private.decrypt(Pkcs1v15Encrypt, data)?)
    }
}

pub fn server_hash(server_id: &str, shared_secret: &[u8], public_key_der: &[u8]) -> String {
    let mut hasher = Sha1::new();
    let latin1: Vec<u8> = server_id
        .chars()
        .map(|c| u8::try_from(u32::from(c)).unwrap_or(b'?'))
        .collect();
    hasher.update(&latin1);
    hasher.update(shared_secret);
    hasher.update(public_key_der);
    let mut digest: [u8; 20] = hasher.finalize().into();
    let negative = digest[0] & 0x80 != 0;
    if negative {
        negate_twos_complement(&mut digest);
    }
    let hex: String = digest.iter().map(|byte| format!("{byte:02x}")).collect();
    let magnitude = hex.trim_start_matches('0');
    match (negative, magnitude.is_empty()) {
        (_, true) => String::from("0"),
        (true, false) => format!("-{magnitude}"),
        (false, false) => magnitude.to_owned(),
    }
}

fn negate_twos_complement(bytes: &mut [u8]) {
    let mut carry = true;
    for byte in bytes.iter_mut().rev() {
        let (value, overflow) = (!*byte).overflowing_add(u8::from(carry));
        *byte = value;
        carry = overflow;
    }
}

#[derive(Clone, Copy)]
pub enum Side {
    Server,
    Client,
}

pub struct KeyExchange {
    side: Side,
    protocol: Protocol,
    salt: i64,
    name: String,
    private: StaticSecret,
    authenticate: bool,
}

impl KeyExchange {
    pub fn new(
        side: Side,
        protocol: Protocol,
        salt: i64,
        name: &str,
        private_key: [u8; 32],
        authenticate: bool,
    ) -> KeyExchange {
        KeyExchange {
            side,
            protocol,
            salt,
            name: name.to_owned(),
            private: StaticSecret::from(private_key),
            authenticate,
        }
    }

    pub fn public_der(&self) -> [u8; X25519_PUBLIC_DER_LENGTH] {
        let mut der = [0; X25519_PUBLIC_DER_LENGTH];
        let (prefix, key) = der.split_at_mut(X25519_DER_PREFIX.len());
        prefix.copy_from_slice(&X25519_DER_PREFIX);
        key.copy_from_slice(PublicKey::from(&self.private).as_bytes());
        der
    }

    pub fn session_keys(
        &self,
        peer_public_der: &[u8],
        peer_name: &str,
    ) -> Result<SessionKeys, CryptoError> {
        let shared = self.agree(peer_public_der)?;
        let own_public_der = self.public_der();
        let own = (self.name.as_str(), own_public_der.as_slice());
        let peer = (peer_name, peer_public_der);
        let ((server_name, server_der), (client_name, client_der)) = match self.side {
            Side::Server => (own, peer),
            Side::Client => (peer, own),
        };
        let schedule = Schedule::derive(
            shared.as_bytes(),
            self.salt,
            self.protocol,
            server_name,
            client_name,
        )?;
        let authentication = if self.authenticate {
            AUTHENTICATION_REQUESTED
        } else {
            AUTHENTICATION_SKIPPED
        };
        let mac = keyed_mac(
            &schedule.verify,
            &[
                &self.protocol.number().to_be_bytes(),
                DIGEST_SEPARATOR,
                &self.salt.to_be_bytes(),
                DIGEST_SEPARATOR,
                &[authentication],
                DIGEST_SEPARATOR,
                server_name.as_bytes(),
                DIGEST_SEPARATOR,
                server_der,
                DIGEST_SEPARATOR,
                client_name.as_bytes(),
                DIGEST_SEPARATOR,
                client_der,
            ],
        );
        let integrity: [u8; 32] = mac.clone().finalize().into_bytes().into();
        let session_digest = keyed_mac(
            &schedule.authenticate,
            &[server_der, DIGEST_SEPARATOR, client_der],
        )
        .finalize()
        .into_bytes();
        let mut random = JavaRandom::new(java_hash_code(&integrity));
        let server_to_client = StreamKey::new(schedule.server_to_client, &mut random);
        let client_to_server = StreamKey::new(schedule.client_to_server, &mut random);
        let (outgoing, incoming) = match self.side {
            Side::Server => (server_to_client, client_to_server),
            Side::Client => (client_to_server, server_to_client),
        };
        Ok(SessionKeys {
            mac,
            integrity,
            session_id: base32_hex(&session_digest[..SESSION_ID_BYTES]),
            outgoing,
            incoming,
        })
    }

    fn agree(&self, peer_public_der: &[u8]) -> Result<SharedSecret, CryptoError> {
        let key: [u8; 32] = peer_public_der
            .strip_prefix(&X25519_DER_PREFIX)
            .and_then(|key| key.try_into().ok())
            .ok_or(CryptoError::InvalidPeerKey)?;
        let shared = self.private.diffie_hellman(&PublicKey::from(key));
        if shared.was_contributory() {
            Ok(shared)
        } else {
            Err(CryptoError::InvalidPeerKey)
        }
    }
}

pub struct StreamKey {
    key: [u8; AES_KEY_LENGTH],
    iv: [u8; AES_IV_LENGTH],
}

impl StreamKey {
    fn new(key: [u8; AES_KEY_LENGTH], random: &mut JavaRandom) -> StreamKey {
        let mut iv = [0; AES_IV_LENGTH];
        random.next_bytes(&mut iv);
        StreamKey { key, iv }
    }

    pub(crate) fn key(&self) -> &[u8; AES_KEY_LENGTH] {
        &self.key
    }

    pub(crate) fn iv(&self) -> &[u8; AES_IV_LENGTH] {
        &self.iv
    }
}

pub struct SessionKeys {
    mac: HmacSha256,
    integrity: [u8; 32],
    session_id: String,
    outgoing: StreamKey,
    incoming: StreamKey,
}

impl SessionKeys {
    pub fn integrity(&self) -> &[u8; 32] {
        &self.integrity
    }

    pub fn verify_integrity(&self, signature: &[u8]) -> Result<(), CryptoError> {
        self.mac
            .clone()
            .verify_slice(signature)
            .map_err(|_| CryptoError::IntegrityMismatch)
    }

    pub fn session_id(&self) -> &str {
        &self.session_id
    }

    pub fn outgoing(&self) -> &StreamKey {
        &self.outgoing
    }

    pub fn incoming(&self) -> &StreamKey {
        &self.incoming
    }
}

struct Schedule {
    server_to_client: [u8; AES_KEY_LENGTH],
    client_to_server: [u8; AES_KEY_LENGTH],
    authenticate: [u8; MAC_KEY_LENGTH],
    verify: [u8; MAC_KEY_LENGTH],
}

impl Schedule {
    fn derive(
        shared_secret: &[u8; 32],
        salt: i64,
        protocol: Protocol,
        server_name: &str,
        client_name: &str,
    ) -> Result<Schedule, CryptoError> {
        let salt: Vec<u8> = std::iter::once(salt)
            .chain(SALT_SUFFIX)
            .flat_map(i64::to_be_bytes)
            .collect();
        let hkdf = Hkdf::<Sha256>::new(Some(&salt), shared_secret);
        let authentication = format!("a={server_name};b={client_name}");
        let connection = format!("{authentication};protocol={}", protocol.number());
        Ok(Schedule {
            server_to_client: expand(&hkdf, "a_to_b;", &connection)?,
            client_to_server: expand(&hkdf, "b_to_a;", &connection)?,
            authenticate: expand(&hkdf, "authenticate;", &authentication)?,
            verify: expand(&hkdf, "verify;", &authentication)?,
        })
    }
}

fn expand<const LENGTH: usize>(
    hkdf: &Hkdf<Sha256>,
    label: &str,
    context: &str,
) -> Result<[u8; LENGTH], CryptoError> {
    let mut output = [0; LENGTH];
    hkdf.expand_multi_info(&[label.as_bytes(), context.as_bytes()], &mut output)
        .map_err(CryptoError::KeyDerivation)?;
    Ok(output)
}

fn keyed_mac(key: &[u8; MAC_KEY_LENGTH], parts: &[&[u8]]) -> HmacSha256 {
    let mut block = Key::<HmacSha256>::default();
    block[..MAC_KEY_LENGTH].copy_from_slice(key);
    let mut mac = <HmacSha256 as Mac>::new(&block);
    for part in parts {
        mac.update(part);
    }
    mac
}

fn java_hash_code(bytes: &[u8]) -> i32 {
    bytes.iter().fold(1i32, |hash, &byte| {
        hash.wrapping_mul(31)
            .wrapping_add(i32::from(byte.cast_signed()))
    })
}

struct JavaRandom {
    seed: u64,
}

impl JavaRandom {
    const MULTIPLIER: u64 = 0x5_DEEC_E66D;
    const INCREMENT: u64 = 0xB;
    const MASK: u64 = (1 << 48) - 1;

    fn new(seed: i32) -> JavaRandom {
        JavaRandom {
            seed: (i64::from(seed).cast_unsigned() ^ Self::MULTIPLIER) & Self::MASK,
        }
    }

    fn next_int(&mut self) -> i32 {
        self.seed = self
            .seed
            .wrapping_mul(Self::MULTIPLIER)
            .wrapping_add(Self::INCREMENT)
            & Self::MASK;
        (self.seed >> 16) as i32
    }

    fn next_bytes(&mut self, out: &mut [u8]) {
        for chunk in out.chunks_mut(size_of::<i32>()) {
            let random = self.next_int().to_le_bytes();
            chunk.copy_from_slice(&random[..chunk.len()]);
        }
    }
}

fn base32_hex(bytes: &[u8]) -> String {
    let mut encoded = String::new();
    let mut buffer = 0u32;
    let mut bits = 0;
    for &byte in bytes {
        buffer = (buffer << u8::BITS) | u32::from(byte);
        bits += u8::BITS;
        while bits >= BASE32_BITS {
            bits -= BASE32_BITS;
            encoded.push(char::from(BASE32_HEX[(buffer >> bits) as usize % 32]));
        }
    }
    encoded
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::collections::HashMap;

    use rsa::pkcs8::DecodePublicKey;
    use rsa::rand_core::OsRng;
    use rsa::{Pkcs1v15Encrypt, RsaPublicKey};

    #[test]
    fn server_hash_matches_known_vectors() {
        assert_eq!(
            server_hash("Notch", &[], &[]),
            "4ed1f46bbe04bc756bcb17c0c7ce3e4632f06a48"
        );
        assert_eq!(
            server_hash("jeb_", &[], &[]),
            "-7c9d5b0044c130109a5d7b5fb5c317c02b4e28c1"
        );
        assert_eq!(
            server_hash("simon", &[], &[]),
            "88e16a1019277b15d58faf0541e11910eb756f6"
        );
    }

    #[test]
    fn server_hash_digests_id_secret_and_key_in_order() {
        assert_eq!(
            server_hash("No", b"tc", b"h"),
            server_hash("Notch", &[], &[])
        );
    }

    #[test]
    fn server_hash_encodes_server_id_as_latin1() {
        assert_eq!(server_hash("é", &[], &[]), server_hash("", &[0xE9], &[]));
        assert_eq!(server_hash("€", &[], &[]), server_hash("?", &[], &[]));
    }

    #[test]
    fn public_key_is_x509_rsa_1024() {
        let key = ServerKey::generate().unwrap();
        let der = key.public_der();
        assert_eq!(der.len(), 162);
        assert_eq!(
            &der[..22],
            &[
                0x30, 0x81, 0x9F, 0x30, 0x0D, 0x06, 0x09, 0x2A, 0x86, 0x48, 0x86, 0xF7, 0x0D, 0x01,
                0x01, 0x01, 0x05, 0x00, 0x03, 0x81, 0x8D, 0x00
            ]
        );
    }

    #[test]
    fn decrypts_what_the_public_key_encrypts() {
        let key = ServerKey::generate().unwrap();
        let public = RsaPublicKey::from_public_key_der(key.public_der()).unwrap();
        let secret = [7u8; 16];
        let encrypted = public
            .encrypt(&mut OsRng, Pkcs1v15Encrypt, &secret)
            .unwrap();
        assert_eq!(encrypted.len(), 128);
        assert_eq!(key.decrypt(&encrypted).unwrap(), secret.to_vec());
    }

    #[test]
    fn rejects_garbage_ciphertext() {
        let key = ServerKey::generate().unwrap();
        assert!(key.decrypt(&[0u8; 128]).is_err());
        assert!(key.decrypt(&[1, 2, 3]).is_err());
    }

    const VECTORS: &str = include_str!("../tests/data/key_exchange_vectors.txt");

    fn vectors() -> Vec<HashMap<&'static str, &'static str>> {
        let vectors: Vec<HashMap<_, _>> = VECTORS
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

    #[test]
    fn mv_11_internal_values_match_the_mojang_vectors() {
        for vector in vectors() {
            let protocol = Protocol::from_number(vector["protocol"].parse().unwrap()).unwrap();
            let salt = vector["salt"].parse().unwrap();
            let exchange = KeyExchange::new(
                Side::Server,
                protocol,
                salt,
                "server",
                bytes(vector["server_private"]).try_into().unwrap(),
                vector["authenticate"].parse().unwrap(),
            );
            let client_der = bytes(vector["client_public_der"]);
            let shared = exchange.agree(&client_der).unwrap();
            assert_eq!(shared.as_bytes().to_vec(), bytes(vector["shared_secret"]));
            let schedule =
                Schedule::derive(shared.as_bytes(), salt, protocol, "server", vector["name"])
                    .unwrap();
            assert_eq!(
                schedule.server_to_client.to_vec(),
                bytes(vector["key_server_to_client"])
            );
            assert_eq!(
                schedule.client_to_server.to_vec(),
                bytes(vector["key_client_to_server"])
            );
            assert_eq!(
                schedule.authenticate.to_vec(),
                bytes(vector["key_authenticate"])
            );
            assert_eq!(schedule.verify.to_vec(), bytes(vector["key_verify"]));
            let keys = exchange.session_keys(&client_der, vector["name"]).unwrap();
            assert_eq!(
                keys.outgoing().iv().to_vec(),
                bytes(vector["iv_server_to_client"])
            );
            assert_eq!(
                keys.incoming().iv().to_vec(),
                bytes(vector["iv_client_to_server"])
            );
        }
    }

    #[test]
    fn java_random_matches_the_jdk() {
        let mut random = JavaRandom::new(42);
        assert_eq!(random.next_int(), -1_170_105_035);
        assert_eq!(random.next_int(), 234_785_527);
    }

    #[test]
    fn the_hash_code_of_bytes_matches_the_jdk() {
        assert_eq!(java_hash_code(&[1, 2, 3]), 30817);
        assert_eq!(java_hash_code(&[0xFF]), 30);
    }
}
