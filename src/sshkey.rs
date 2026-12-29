//! Checking SSH public keys and labels before they reach `authorized_keys`.
//!
//! `stix hub add-key` runs as root (rulebook §16), so its input is parsed
//! strictly: exactly one ed25519 public key whose encoded blob is well formed,
//! and a short label of `[A-Za-z0-9._-]`. Entries are written as
//! `restrict ssh-ed25519 <blob> stix:<label>`.

use std::fmt;

use crate::error::{Error, ErrorKind, Result};

const KEY_TYPE: &str = "ssh-ed25519";
const LABEL_PREFIX: &str = "stix:";
/// Length of a decoded ed25519 public-key blob: 4 + 11 ("ssh-ed25519") + 4 + 32.
const BLOB_LEN: usize = 51;
const LABEL_MAX: usize = 64;

/// A validated ed25519 public key (type and base64 blob, no comment).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PublicKey {
    blob_b64: String,
}

/// A validated key label, such as `node-node01.local`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Label(String);

impl fmt::Display for PublicKey {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{KEY_TYPE} {}", self.blob_b64)
    }
}

impl Label {
    /// The label as text.
    pub fn as_str(&self) -> &str {
        &self.0
    }
}

impl fmt::Display for Label {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.0)
    }
}

impl PublicKey {
    /// Parses one public-key line (`ssh-ed25519 <base64> [comment]`); the comment is dropped.
    ///
    /// # Errors
    /// [`ErrorKind::BadInput`] unless the line is a single, well-formed ed25519 key.
    pub fn parse(line: &str) -> Result<Self> {
        let bad = |why: &str| Error::new(ErrorKind::BadInput, format!("not an ed25519 public key: {why}"));
        if line.chars().any(|c| c.is_control() && c != '\n') || line.trim_end_matches('\n').contains('\n') {
            return Err(bad("must be one line with no control characters"));
        }
        let mut fields = line.split_whitespace();
        if fields.next() != Some(KEY_TYPE) {
            return Err(bad("type must be ssh-ed25519"));
        }
        let blob_b64 = fields.next().ok_or_else(|| bad("key data missing"))?;
        let blob = decode_base64(blob_b64).ok_or_else(|| bad("key data is not valid base64"))?;
        if !blob_is_ed25519(&blob) {
            return Err(bad("key data is not an ed25519 key"));
        }
        Ok(Self { blob_b64: blob_b64.to_string() })
    }

    /// The `authorized_keys` line for this key: restricted, labelled.
    pub fn authorized_line(&self, label: &Label) -> String {
        format!("restrict {self} {LABEL_PREFIX}{label}")
    }
}

impl Label {
    /// Parses a label: 1–64 characters of `[A-Za-z0-9._-]`, not starting with `-` or `.`.
    ///
    /// # Errors
    /// [`ErrorKind::BadInput`] for anything else.
    pub fn parse(s: &str) -> Result<Self> {
        let ok_chars = s.chars().all(|c| c.is_ascii_alphanumeric() || matches!(c, '.' | '_' | '-'));
        let ok_start = !s.starts_with('-') && !s.starts_with('.');
        if s.is_empty() || s.len() > LABEL_MAX || !ok_chars || !ok_start {
            return Err(Error::new(
                ErrorKind::BadInput,
                format!("bad label {s:?}: use 1-{LABEL_MAX} of A-Z a-z 0-9 . _ - (not starting with - or .)"),
            ));
        }
        Ok(Self(s.to_string()))
    }
}

/// The new `authorized_keys` content: `existing` without any line for the same
/// label or the same key, plus the line for `key`. Returns the content and
/// whether an older entry was replaced.
pub fn replace_entry(existing: &str, key: &PublicKey, label: &Label) -> (String, bool) {
    let mut replaced = false;
    let mut out = String::new();
    for line in existing.lines() {
        let same_label = label_of(line) == Some(label.0.as_str());
        let same_key = line.split_whitespace().any(|f| f == key.blob_b64);
        if same_label || same_key {
            replaced = true;
            continue;
        }
        out.push_str(line);
        out.push('\n');
    }
    out.push_str(&key.authorized_line(label));
    out.push('\n');
    (out, replaced)
}

/// `existing` without the line(s) labelled `label`, and whether any was removed.
pub fn remove_label(existing: &str, label: &str) -> (String, bool) {
    let mut removed = false;
    let mut out = String::new();
    for line in existing.lines() {
        if label_of(line) == Some(label) {
            removed = true;
            continue;
        }
        out.push_str(line);
        out.push('\n');
    }
    (out, removed)
}

/// The label that `key` has in `existing`, empty for a line without one; `None` when it isn't there.
pub fn label_for<'a>(existing: &'a str, key: &PublicKey) -> Option<&'a str> {
    let line = existing.lines().find(|line| line.split_whitespace().any(|f| f == key.blob_b64))?;
    Some(label_of(line).unwrap_or_default())
}

/// Whether `existing` has a line labelled `label`.
pub fn has_label(existing: &str, label: &str) -> bool {
    existing.lines().any(|line| label_of(line) == Some(label))
}

/// The stix label at the end of an `authorized_keys` line, if it has one.
fn label_of(line: &str) -> Option<&str> {
    line.split_whitespace().last()?.strip_prefix(LABEL_PREFIX)
}

fn blob_is_ed25519(blob: &[u8]) -> bool {
    let type_len = KEY_TYPE.len();
    blob.len() == BLOB_LEN
        && blob[..4] == u32_be(type_len)
        && &blob[4..4 + type_len] == KEY_TYPE.as_bytes()
        && blob[4 + type_len..8 + type_len] == u32_be(32)
}

fn u32_be(n: usize) -> [u8; 4] {
    u32::try_from(n).unwrap_or(u32::MAX).to_be_bytes()
}

/// Decodes standard, padded base64. `None` for anything malformed.
fn decode_base64(s: &str) -> Option<Vec<u8>> {
    fn value(c: u8) -> Option<u32> {
        match c {
            b'A'..=b'Z' => Some(u32::from(c - b'A')),
            b'a'..=b'z' => Some(u32::from(c - b'a') + 26),
            b'0'..=b'9' => Some(u32::from(c - b'0') + 52),
            b'+' => Some(62),
            b'/' => Some(63),
            _ => None,
        }
    }
    let bytes = s.as_bytes();
    if bytes.is_empty() || !bytes.len().is_multiple_of(4) {
        return None;
    }
    let mut out = Vec::with_capacity(bytes.len() / 4 * 3);
    let chunks = bytes.chunks(4);
    let last = chunks.len() - 1;
    for (i, chunk) in chunks.enumerate() {
        let pad = chunk.iter().rev().take_while(|&&c| c == b'=').count();
        if pad > 2 || (pad > 0 && i != last) {
            return None;
        }
        let mut n = 0u32;
        for &c in &chunk[..4 - pad] {
            n = (n << 6) | value(c)?;
        }
        n <<= 6 * pad;
        let three = n.to_be_bytes();
        out.extend_from_slice(&three[1..4 - pad]);
    }
    Some(out)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Test helper: standard padded base64.
    fn encode_base64(data: &[u8]) -> String {
        const ABC: &[u8] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";
        let mut out = String::new();
        for chunk in data.chunks(3) {
            let b = [chunk[0], *chunk.get(1).unwrap_or(&0), *chunk.get(2).unwrap_or(&0)];
            let n = (u32::from(b[0]) << 16) | (u32::from(b[1]) << 8) | u32::from(b[2]);
            for i in 0..4 {
                if i <= chunk.len() {
                    out.push(ABC[((n >> (18 - 6 * i)) & 63) as usize] as char);
                } else {
                    out.push('=');
                }
            }
        }
        out
    }

    fn blob(fill: u8) -> Vec<u8> {
        let mut b = Vec::new();
        b.extend_from_slice(&11u32.to_be_bytes());
        b.extend_from_slice(b"ssh-ed25519");
        b.extend_from_slice(&32u32.to_be_bytes());
        b.extend_from_slice(&[fill; 32]);
        b
    }

    fn key_line(fill: u8) -> String {
        format!("ssh-ed25519 {} stix:node-a", encode_base64(&blob(fill)))
    }

    #[test]
    fn standard_format_key_parses() {
        // Same layout as ssh-keygen output: type, 68-character base64 blob, comment.
        let line = "ssh-ed25519 AAAAC3NzaC1lZDI1NTE5AAAAIHVbXUiys61fp05wWaXvxugz4RjauynH/KfyoN0SgiwC test@host";
        let k = PublicKey::parse(line).unwrap();
        assert_eq!(k.to_string(), "ssh-ed25519 AAAAC3NzaC1lZDI1NTE5AAAAIHVbXUiys61fp05wWaXvxugz4RjauynH/KfyoN0SgiwC");
    }

    #[test]
    fn built_key_parses_and_drops_comment() {
        let k = PublicKey::parse(&key_line(7)).unwrap();
        assert!(!k.to_string().contains("stix:"));
    }

    #[test]
    fn rejects_other_key_types_and_junk() {
        for bad in [
            "",
            "ssh-rsa AAAAB3NzaC1yc2EAAAADAQABAAABAQ== x",
            "ssh-ed25519",
            "ssh-ed25519 not*base64",
            "ssh-ed25519 AAAA",
            &format!("ssh-ed25519 {}", encode_base64(&blob(1)[..50])),
            &format!("{}\nssh-ed25519 AAAA", key_line(1)),
            &format!("{}\u{7}", key_line(1)),
        ] {
            let e = PublicKey::parse(bad).unwrap_err();
            assert_eq!(e.kind(), ErrorKind::BadInput, "accepted: {bad:?}");
        }
    }

    #[test]
    fn labels() {
        for ok in ["node-node01.local", "client-a.b_c", "x"] {
            assert!(Label::parse(ok).is_ok(), "{ok}");
        }
        for bad in ["", "-x", ".x", "has space", "semi;colon", "quote'", "node:x", &"a".repeat(65)] {
            assert!(Label::parse(bad).is_err(), "{bad}");
        }
    }

    #[test]
    fn replace_entry_adds_and_replaces() {
        let label = Label::parse("node-a").unwrap();
        let other = Label::parse("node-b").unwrap();
        let k1 = PublicKey::parse(&key_line(1)).unwrap();
        let k2 = PublicKey::parse(&key_line(2)).unwrap();

        let (first, replaced) = replace_entry("", &k1, &label);
        assert!(!replaced);
        assert_eq!(first, format!("restrict {k1} stix:node-a\n"));

        let (both, _) = replace_entry(&first, &k2, &other);
        assert_eq!(both.lines().count(), 2);

        // Same label, new key: the old node-a line goes.
        let k3 = PublicKey::parse(&key_line(3)).unwrap();
        let (swapped, replaced) = replace_entry(&both, &k3, &label);
        assert!(replaced);
        assert_eq!(swapped.lines().count(), 2);
        assert!(!swapped.contains(&k1.to_string()));
        assert!(swapped.contains(&k2.to_string()));

        // Same key under a new label: no duplicate key line.
        let (moved, replaced) = replace_entry(&swapped, &k2, &Label::parse("node-c").unwrap());
        assert!(replaced);
        assert_eq!(moved.matches(&k2.to_string()).count(), 1);
    }

    #[test]
    fn replace_entry_keeps_unrelated_lines() {
        let existing = "# admin note\nrestrict ssh-ed25519 AAAAOTHER other@host\n";
        let k = PublicKey::parse(&key_line(9)).unwrap();
        let (out, replaced) = replace_entry(existing, &k, &Label::parse("client-x").unwrap());
        assert!(!replaced);
        assert!(out.starts_with(existing));
    }

    #[test]
    fn base64_round_trip_and_rejects() {
        for len in 1..10u8 {
            let data: Vec<u8> = (0..len).map(|i| i.wrapping_mul(37)).collect();
            assert_eq!(decode_base64(&encode_base64(&data)).unwrap(), data);
        }
        assert!(decode_base64("A=AA").is_none());
        assert!(decode_base64("AAA").is_none());
        assert!(decode_base64("AA==AAAA").is_none());
    }

    #[test]
    fn remove_label_drops_only_that_label() {
        let a = key_line(1);
        let b = key_line(2);
        let list = format!("restrict {a} stix:node-a\nrestrict {b} stix:node-b\n");
        let (left, removed) = remove_label(&list, "node-a");
        assert!(removed);
        assert_eq!(left, format!("restrict {b} stix:node-b\n"));
        assert_eq!(remove_label(&left, "node-a"), (left.clone(), false));
        assert_eq!(remove_label(&left, "node-"), (left.clone(), false), "whole labels only");
    }
}
