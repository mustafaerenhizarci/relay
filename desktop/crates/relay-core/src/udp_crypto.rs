//! Encryption for the UDP pointer channel.
//!
//! Datagram: `token_id (u32 BE) | seq (u64 BE) | ChaCha20-Poly1305 ciphertext`.
//! Nonce: 4 zero bytes followed by `seq` as u64 BE. The header is
//! authenticated as associated data. Sequence numbers must strictly increase.

use chacha20poly1305::aead::{Aead, KeyInit, Payload};
use chacha20poly1305::{ChaCha20Poly1305, Key, Nonce};

const HEADER: usize = 12;

fn nonce(seq: u64) -> Nonce {
    let mut n = [0u8; 12];
    n[4..].copy_from_slice(&seq.to_be_bytes());
    Nonce::from(n)
}

pub struct Sealer {
    cipher: ChaCha20Poly1305,
    token_id: u32,
    seq: u64,
}

impl Sealer {
    pub fn new(key: [u8; 32], token_id: u32) -> Self {
        Self {
            cipher: ChaCha20Poly1305::new(&Key::from(key)),
            token_id,
            seq: 0,
        }
    }

    pub fn seal(&mut self, plaintext: &[u8]) -> Vec<u8> {
        self.seq += 1;
        let mut out = Vec::with_capacity(HEADER + plaintext.len() + 16);
        out.extend_from_slice(&self.token_id.to_be_bytes());
        out.extend_from_slice(&self.seq.to_be_bytes());
        let ct = self
            .cipher
            .encrypt(
                &nonce(self.seq),
                Payload {
                    msg: plaintext,
                    aad: &out[..HEADER],
                },
            )
            .expect("chacha20poly1305 encryption cannot fail for small inputs");
        out.extend_from_slice(&ct);
        out
    }
}

pub struct Opener {
    cipher: ChaCha20Poly1305,
    token_id: u32,
    last_seq: u64,
}

impl Opener {
    pub fn new(key: [u8; 32], token_id: u32) -> Self {
        Self {
            cipher: ChaCha20Poly1305::new(&Key::from(key)),
            token_id,
            last_seq: 0,
        }
    }

    /// Decrypts a datagram; `None` for a wrong token, an old or replayed
    /// sequence number, or a bad tag.
    pub fn open(&mut self, datagram: &[u8]) -> Option<Vec<u8>> {
        if datagram.len() < HEADER + 16 {
            return None;
        }
        let token_id = u32::from_be_bytes(datagram[0..4].try_into().ok()?);
        let seq = u64::from_be_bytes(datagram[4..12].try_into().ok()?);
        if token_id != self.token_id || seq <= self.last_seq {
            return None;
        }
        let pt = self
            .cipher
            .decrypt(
                &nonce(seq),
                Payload {
                    msg: &datagram[HEADER..],
                    aad: &datagram[..HEADER],
                },
            )
            .ok()?;
        self.last_seq = seq;
        Some(pt)
    }
}
