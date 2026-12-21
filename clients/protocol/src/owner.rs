//! How an app and the brain it started recognize each other.
//!
//! Whoever starts the brain gives it a fresh random token in
//! [`TOKEN_ENV`]. The client sends a fresh nonce and
//! HMAC-SHA256(token, "freefall owner app\n" + nonce) in `session.create`;
//! the brain answers HMAC-SHA256(token, "freefall owner brain\n" + nonce) in
//! `session.created`. The token itself never crosses the socket, a program
//! that only holds the port cannot answer, and the two labels keep one side's
//! proof from being played back as the other's.

use sha2::{Digest, Sha256};

/// The variable the brain reads its token from.
pub const TOKEN_ENV: &str = "FREEFALL_OWNER_TOKEN";
/// A shorter token could be guessed.
pub const MIN_TOKEN: usize = 32;

const BLOCK: usize = 64;

#[derive(Clone, Copy)]
pub enum Role {
    App,
    Brain,
}

impl Role {
    fn label(self) -> &'static str {
        match self {
            Role::App => "freefall owner app\n",
            Role::Brain => "freefall owner brain\n",
        }
    }
}

/// 32 random bytes as 64 hex digits: a token, a nonce or a name nobody can
/// guess.
pub fn random_hex() -> Result<String, String> {
    let mut bytes = [0; 32];
    getrandom::fill(&mut bytes).map_err(|e| format!("this computer has no random bytes: {e}"))?;
    Ok(hex(&bytes))
}

/// HMAC-SHA256(token, role + nonce) as lowercase hex.
pub fn proof(token: &str, role: Role, nonce: &str) -> String {
    hex(&hmac(token.as_bytes(), &[role.label(), nonce].concat()))
}

/// Whether two proofs are equal, in time that does not depend on where they
/// differ.
pub fn matches(a: &str, b: &str) -> bool {
    a.len() == b.len() && a.bytes().zip(b.bytes()).fold(0, |acc, (x, y)| acc | (x ^ y)) == 0
}

fn hmac(key: &[u8], message: &str) -> [u8; 32] {
    let mut block = [0; BLOCK];
    if key.len() > BLOCK {
        block[..32].copy_from_slice(&Sha256::digest(key));
    } else {
        block[..key.len()].copy_from_slice(key);
    }
    let inner = Sha256::new_with_prefix(block.map(|b| b ^ 0x36)).chain_update(message);
    let outer = Sha256::new_with_prefix(block.map(|b| b ^ 0x5c)).chain_update(inner.finalize());
    outer.finalize().into()
}

fn hex(bytes: &[u8]) -> String {
    bytes.iter().map(|b| format!("{b:02x}")).collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn hmac_matches_the_standard_vectors() {
        // RFC 4231, cases 2 and 6 (a key longer than the block).
        assert_eq!(
            hex(&hmac(b"Jefe", "what do ya want for nothing?")),
            "5bdcc146bf60754e6a042426089575c75a003f089d2739839dec58b964ec3843"
        );
        assert_eq!(
            hex(&hmac(
                &[0xaa; 131],
                "Test Using Larger Than Block-Size Key - Hash Key First"
            )),
            "60e431591ee0b67f0d8a26aacbf5b77f8e0bc6213728c5140546040f0ee37f54"
        );
    }

    #[test]
    fn each_side_has_its_own_proof() {
        // hmac.new(b"t" * 32, b"freefall owner app\n" + b"n" * 32, "sha256").hexdigest() in Python
        const APP: &str = "414478ee5e3b3849c5c20943ae231d5df63f434a806eda17eb925f534425b349";
        const BRAIN: &str = "7347298f512ba4252d77c5c7b308848cf08b82624d70ba197e0e83f342a32351";
        let (token, nonce) = ("t".repeat(32), "n".repeat(32));
        let app = proof(&token, Role::App, &nonce);
        assert_eq!(
            (app.as_str(), proof(&token, Role::Brain, &nonce).as_str()),
            (APP, BRAIN)
        );
        assert!(matches(&app, APP) && !matches(&app, BRAIN) && !matches(&app, "short"));
    }

    #[test]
    fn random_names_are_fresh_and_long_enough_for_a_token() {
        let (a, b) = (random_hex().unwrap(), random_hex().unwrap());
        assert!(a.len() >= MIN_TOKEN && a.bytes().all(|c| c.is_ascii_hexdigit()));
        assert_ne!(a, b);
    }
}
