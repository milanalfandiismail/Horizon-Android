//! Minimal empty-manifest client for Horizon's configuration payload negotiation.
//!
//! Android does not expose raw application payloads yet. It still has to answer
//! the server's protocol Query, or current Horizon servers disconnect it before
//! known packs. Required declarations from a server are rejected because this
//! client cannot honor them; optional declarations are simply left unused.
use crate::buf::{Reader, Writer};

pub const CHANNEL: &str = "horizon:payloads";
pub const BUILD_CHANNEL: &str = "horizon:build";
const RAW_PROTOCOL: u8 = 1;
const MAX_CONTROL_BYTES: usize = 1_048_576;
const MAX_RECORDS: usize = 4096;
const MAX_STRING: usize = 32767;

#[derive(Default)]
pub struct Negotiation {
    offered: bool,
    frozen: bool,
}

impl Negotiation {
    /// Consume one Query or Offer and return this client's empty Offer once.
    pub fn receive(&mut self, data: &[u8]) -> Result<Option<Vec<u8>>, String> {
        if data.len() > MAX_CONTROL_BYTES {
            return Err("payload negotiation: MetadataTooLarge".into());
        }
        if self.frozen {
            return Err("payload negotiation: Frozen".into());
        }
        let mut r = Reader::new(data);
        let tag = r.u8().map_err(|e| e.to_string())?;
        let peer = r.u8().ok();
        if peer != Some(RAW_PROTOCOL) {
            return Err(format!(
                "Horizon raw protocol version mismatch: local {RAW_PROTOCOL}, peer {peer:?}"
            ));
        }
        match tag {
            0 => {}
            1 => self.read_offer(&mut r)?,
            _ => return Err("payload negotiation: InvalidFlags".into()),
        }
        if r.remaining() != 0 {
            return Err("payload negotiation: TrailingBytes".into());
        }
        if tag == 1 {
            self.frozen = true;
        }
        Ok(self.offer())
    }

    fn read_offer(&self, r: &mut Reader<'_>) -> Result<(), String> {
        let count = r.count(MAX_RECORDS).map_err(|e| e.to_string())?;
        for _ in 0..count {
            if r.u8().map_err(|e| e.to_string())? > 1 {
                return Err("payload negotiation: InvalidFlags".into());
            }
            let id = r.string(MAX_STRING).map_err(|e| e.to_string())?;
            if r.u8().map_err(|e| e.to_string())? > 2 {
                return Err("payload negotiation: InvalidFlags".into());
            }
            r.string(MAX_STRING).map_err(|e| e.to_string())?;
            let optional = match r.u8().map_err(|e| e.to_string())? {
                0 => false,
                1 => true,
                _ => return Err("payload negotiation: InvalidFlags".into()),
            };
            if !optional {
                return Err(format!(
                    "incompatible payload {id}: Missing; Android has no raw payload declarations"
                ));
            }
        }
        Ok(())
    }

    fn offer(&mut self) -> Option<Vec<u8>> {
        if std::mem::replace(&mut self.offered, true) {
            return None;
        }
        // Offer, raw-protocol revision 1, zero declaration records.
        Some(vec![1, RAW_PROTOCOL, 0])
    }
}

/// The build name must precede the first negotiation control message.
pub fn build_payload(build: &str) -> Vec<u8> {
    let mut w = Writer::new();
    w.string(build);
    w.data
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn query_receives_the_empty_protocol_one_offer_once() {
        let mut negotiation = Negotiation::default();
        assert_eq!(negotiation.receive(&[0, 1]).unwrap(), Some(vec![1, 1, 0]));
        assert_eq!(negotiation.receive(&[0, 1]).unwrap(), None);
    }

    #[test]
    fn wrong_protocol_and_trailing_bytes_are_rejected() {
        let error = Negotiation::default().receive(&[0, 2]).unwrap_err();
        assert!(error.contains("local 1, peer Some(2)"));
        let error = Negotiation::default().receive(&[0, 1, 0]).unwrap_err();
        assert!(error.contains("TrailingBytes"));
    }

    #[test]
    fn a_required_unsupported_declaration_is_rejected() {
        // One configuration record: "a:b", to-client, version "1", required.
        let offer = [1, 1, 1, 0, 3, b'a', b':', b'b', 0, 1, b'1', 0];
        let error = Negotiation::default().receive(&offer).unwrap_err();
        assert!(error.contains("incompatible payload a:b: Missing"));
    }
}
