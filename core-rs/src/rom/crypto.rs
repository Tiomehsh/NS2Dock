//! Standard cryptography for reading metadata with keys supplied by the user.
//! Key material stays in memory, never in command output or caches.
use super::container::{field, u32_at, HEADER_SIZE};
use aes::{
    cipher::{BlockDecrypt, BlockEncrypt, KeyInit, KeyIvInit, StreamCipher, StreamCipherSeek},
    Aes128,
};
use anyhow::{ensure, Context, Result};
use rsa::{BigUint, Pss, RsaPublicKey};
use sha2::{Digest, Sha256};
use std::{
    collections::HashMap,
    fs::File,
    io::{BufRead, BufReader},
    path::Path,
};
use xts_mode::Xts128;
use zeroize::{Zeroize, Zeroizing};

pub type Header = [u8; HEADER_SIZE];
pub type Key = Zeroizing<[u8; 16]>;

#[derive(Default)]
pub struct Keys {
    data: HashMap<String, Zeroizing<Vec<u8>>>,
}
impl Keys {
    fn parse(mut r: impl BufRead) -> Result<Self> {
        let mut values = HashMap::new();
        let mut line = Zeroizing::new(Vec::new());
        loop {
            line.zeroize();
            if r.read_until(b'\n', &mut line)? == 0 {
                break;
            }
            let Ok(text) = std::str::from_utf8(&line) else {
                continue;
            };
            let Some((name, value)) = text.trim().split_once('=') else {
                continue;
            };
            let name = name.trim();
            if name != "header_key"
                && !name.starts_with("key_area_key_")
                && !name.starts_with("titlekek_")
            {
                continue;
            }
            if let Ok(bytes) = hex::decode(value.trim()) {
                let bytes = Zeroizing::new(bytes);
                if !bytes.is_empty() {
                    values.insert(name.to_string(), bytes);
                }
            }
        }
        Ok(Self { data: values })
    }

    pub fn load(path: Option<&Path>) -> Result<Self> {
        match path {
            Some(p) => Self::parse(BufReader::new(File::open(p)?)),
            None => Ok(Self::default()),
        }
    }

    fn cipher(&self, name: &str) -> Result<Aes128> {
        let bytes = self
            .data
            .get(name)
            .with_context(|| format!("缺少 {name}"))?;
        Aes128::new_from_slice(bytes).map_err(|_| anyhow::anyhow!("{name} 长度无效"))
    }

    pub fn xts(&self) -> Option<Xts128<Aes128>> {
        let k = self.data.get("header_key")?;
        if k.len() != 32 {
            return None;
        }
        Some(Xts128::new(
            Aes128::new_from_slice(&k[..16]).ok()?,
            Aes128::new_from_slice(&k[16..]).ok()?,
        ))
    }

    pub fn body_key(&self, hdr: &Header, tickets: &HashMap<[u8; 16], Ticket>) -> Result<Key> {
        let gen = generation(hdr).saturating_sub(1);
        let id = field::<16>(hdr, 0x230)?;
        let (cipher, block) = if id != [0; 16] {
            let ticket = tickets.get(&id).context("缺少对应 .tik Ticket")?;
            ensure!(ticket.common, "个性化 Ticket（非通用）");
            (
                self.cipher(&format!("titlekek_{gen:02x}"))?,
                ticket.encrypted,
            )
        } else {
            let kind = match hdr[0x207] {
                1 => "ocean",
                2 => "system",
                _ => "application",
            };
            (
                self.cipher(&format!("key_area_key_{kind}_{gen:02x}"))?,
                field(hdr, 0x320)?,
            )
        };
        let mut key = Zeroizing::new(block);
        cipher.decrypt_block((&mut *key).into());
        Ok(key)
    }

    /// Re-encode only the metadata fields from a known format revision.
    /// Callers must match the unchanged original signature before accepting it.
    pub fn revision(&self, hdr: &Header, distribution: u8, revision: u8) -> Option<Header> {
        if has_rights(hdr) {
            return None;
        }
        let key = |n: u8| {
            self.cipher(&format!(
                "key_area_key_application_{:02x}",
                n.saturating_sub(1)
            ))
            .ok()
        };
        let current = key(generation(hdr))?;
        let original = key(revision)?;
        let mut restored = *hdr;
        restored[0x204] = distribution;
        restored[0x206] = revision.min(2);
        restored[0x220] = if revision > 2 { revision } else { 0 };
        for bytes in restored[0x300..0x340].chunks_exact_mut(16) {
            let block = aes::Block::from_mut_slice(bytes);
            current.decrypt_block(block);
            original.encrypt_block(block);
        }
        Some(restored)
    }
}

pub struct Ticket {
    pub id: [u8; 16],
    pub common: bool,
    encrypted: [u8; 16],
}
impl Ticket {
    pub fn parse(data: &[u8]) -> Option<Self> {
        let start = match u32_at(data, 0).ok()? {
            0x010000 | 0x010003 => 0x240,
            0x010001 | 0x010004 => 0x140,
            0x010002 | 0x010005 => 0x7c,
            _ => return None,
        };
        let body = data.get(start..start + 0x180)?;
        Some(Self {
            id: field(body, 0x160).ok()?,
            common: body[0x141] == 0,
            encrypted: field(body, 0x40).ok()?,
        })
    }
}

pub fn has_rights(h: &Header) -> bool {
    h[0x230..0x240].iter().any(|v| *v != 0)
}
pub fn generation(h: &Header) -> u8 {
    h[0x206].max(h[0x220])
}
pub fn decode(xts: &Xts128<Aes128>, mut hdr: Header) -> Result<Header> {
    xts.decrypt_area(&mut hdr, 512, 0, u128::to_be_bytes);
    ensure!(
        matches!(&hdr[0x200..0x204], b"NCA2" | b"NCA3"),
        "NCA 头部无效"
    );
    Ok(hdr)
}
pub fn encode(xts: &Xts128<Aes128>, mut hdr: Header) -> Header {
    xts.encrypt_area(&mut hdr, 512, 0, u128::to_be_bytes);
    hdr
}
pub fn ctr(key: &Key, upper: [u8; 8], pos: u64, data: &mut [u8]) -> Result<()> {
    let mut iv = [0u8; 16];
    iv[..8].copy_from_slice(&upper);
    let mut cipher = ctr::Ctr64BE::<Aes128>::new((&**key).into(), &iv.into());
    cipher
        .try_seek(pos)
        .map_err(|_| anyhow::anyhow!("AES-CTR 偏移溢出"))?;
    cipher
        .try_apply_keystream(data)
        .map_err(|_| anyhow::anyhow!("AES-CTR 长度溢出"))
}

pub struct Verifier(RsaPublicKey);
impl Verifier {
    pub fn new(modulus: &[u8]) -> Result<Self> {
        ensure!(modulus.len() == 256, "RSA-2048 公钥长度无效");
        Ok(Self(RsaPublicKey::new(
            BigUint::from_bytes_be(modulus),
            65537u32.into(),
        )?))
    }
    pub fn valid(&self, h: &Header) -> bool {
        self.0
            .verify(
                Pss::new_with_salt::<Sha256>(32),
                &Sha256::digest(&h[0x200..0x400]),
                &h[0x100..0x200],
            )
            .is_ok()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn keys_and_sector_roundtrip() -> Result<()> {
        let material = (0..32).collect::<Vec<u8>>();
        let input = format!(
            " #test\nheader_key = {}\nheader_key=xx\nother=value\n",
            hex::encode(material)
        );
        let keys = Keys::parse(input.as_bytes())?;
        assert_eq!(keys.data.len(), 1);
        let xts = keys.xts().unwrap();
        let mut h = [0; HEADER_SIZE];
        h[0x200..0x204].copy_from_slice(b"NCA3");
        let raw = encode(&xts, h);
        assert_ne!(&raw[..512], &raw[1024..1536]);
        assert_eq!(decode(&xts, raw)?, h);
        Ok(())
    }
    #[test]
    fn unaligned_ctr() -> Result<()> {
        let k = Zeroizing::new([0u8; 16]);
        let iv = 12345678u64.to_be_bytes();
        let mut data = [0; 127];
        ctr(&k, iv, 0, &mut data)?;
        ctr(&k, iv, 13, &mut data[13..51])?;
        assert_eq!(data[13..51], [0; 38]);
        Ok(())
    }
}
