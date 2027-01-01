//! Pairing with a 6-digit code. SPAKE2 turns the short code into a strong shared key, so somebody
//! on the network gets one guess per try and learns nothing from listening. Both certificates are
//! part of it: a device sitting in between ends up with a different key.

use anyhow::{anyhow, Result};
use ring::{
    hmac,
    rand::{SecureRandom, SystemRandom},
};
use soundsetu_net::Fingerprint;
use spake2::{Ed25519Group, Identity, Password, Spake2};

/// Six random digits.
pub fn new_code() -> Result<String> {
    let mut bytes = [0; 4];
    let random = SystemRandom::new();
    random
        .fill(&mut bytes)
        .map_err(|_| anyhow!("no random numbers"))?;
    Ok(format!("{:06}", u32::from_le_bytes(bytes) % 1_000_000))
}

/// One try with one code.
pub struct Try {
    state: Spake2<Ed25519Group>,
    /// For the other device.
    pub message: Vec<u8>,
    is_main: bool,
}

impl Try {
    /// `main` and `other` are the keys this device sees on the connection.
    pub fn new(code: &str, main: Fingerprint, other: Fingerprint, is_main: bool) -> Self {
        let password = Password::new(code);
        let (a, b) = (
            Identity::new(main.to_string().as_bytes()),
            Identity::new(other.to_string().as_bytes()),
        );
        let (state, message) = if is_main {
            Spake2::<Ed25519Group>::start_a(&password, &a, &b)
        } else {
            Spake2::<Ed25519Group>::start_b(&password, &a, &b)
        };
        Self {
            state,
            message,
            is_main,
        }
    }

    /// `None` if the message of the other device is damaged.
    pub fn finish(self, theirs: &[u8]) -> Option<Agreement> {
        let key = self.state.finish(theirs).ok()?;
        Some(Agreement {
            key: hmac::Key::new(hmac::HMAC_SHA256, &key),
            is_main: self.is_main,
        })
    }
}

/// Both sides have a key now, but only [`Agreement::check`] tells whether it is the same one.
pub struct Agreement {
    key: hmac::Key,
    is_main: bool,
}

fn role(is_main: bool) -> &'static [u8] {
    if is_main {
        b"soundsetu main"
    } else {
        b"soundsetu other"
    }
}

impl Agreement {
    pub fn proof(&self) -> Vec<u8> {
        hmac::sign(&self.key, role(self.is_main)).as_ref().to_vec()
    }

    pub fn check(&self, their_proof: &[u8]) -> bool {
        hmac::verify(&self.key, role(!self.is_main), their_proof).is_ok()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn key(c: char) -> Fingerprint {
        c.to_string().repeat(64).parse().unwrap()
    }

    fn pair(codes: [&str; 2], phone_seen_by_pc: Fingerprint) -> [bool; 2] {
        let pc = Try::new(codes[0], key('a'), phone_seen_by_pc, true);
        let phone = Try::new(codes[1], key('a'), key('b'), false);
        let (to_phone, to_pc) = (pc.message.clone(), phone.message.clone());
        let (pc, phone) = (pc.finish(&to_pc).unwrap(), phone.finish(&to_phone).unwrap());
        [pc.check(&phone.proof()), phone.check(&pc.proof())]
    }

    #[test]
    fn only_the_same_code_and_the_same_devices_match() {
        assert_eq!(pair(["482915", "482915"], key('b')), [true; 2]);
        assert_eq!(pair(["482915", "482916"], key('b')), [false; 2]);
        // somebody in between shows the PC another certificate
        assert_eq!(pair(["482915", "482915"], key('c')), [false; 2]);
    }

    #[test]
    fn a_proof_cannot_be_sent_back() {
        let pc = Try::new("1", key('a'), key('b'), true);
        let phone = Try::new("1", key('a'), key('b'), false);
        let pc = pc.finish(&phone.message).unwrap();
        assert!(!pc.check(&pc.proof()));
    }

    #[test]
    fn damaged_messages_are_refused() {
        let new = || Try::new("1", key('a'), key('b'), true);
        assert!(new().finish(&[]).is_none());
        assert!(new().finish(&[0x42; 200]).is_none());
        assert!(new().finish(&new().message).is_none());
    }

    #[test]
    fn codes_have_six_digits() {
        for _ in 0..100 {
            let code = new_code().unwrap();
            assert!(code.len() == 6 && code.bytes().all(|b| b.is_ascii_digit()));
        }
    }
}
