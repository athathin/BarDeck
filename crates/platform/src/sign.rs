//! Is this what the developer published? The signature is made on the developer's own PC with a key that is nowhere on GitHub, so
//! not even somebody who gets into the account there can publish an update that is installed.
use windows::core::w;
use windows::Win32::Security::Cryptography::*;

/// The public half of the key all Deck apps are signed with: ECDSA on the curve P-256, as X and Y.
/// `Signing.cs` in DeckKit has the same one.
const KEY: &str = "cxnX/BV9XaWeNaAcsgyqjR3Y8BT5dAL3U7YKNZ8GRFUdZBI1QgTNLtayEn/aldHRALq3ksd6wyOyjTOw8T8FHQ==";

/// SHA-256 in small hexadecimal letters; nothing when Windows cannot tell.
pub fn sha256(b: &[u8]) -> String {
    digest(b).map_or(String::new(), |sum| sum.iter().map(|b| format!("{b:02x}")).collect())
}
fn digest(b: &[u8]) -> Option<[u8; 32]> {
    let mut sum = [0u8; 32];
    unsafe { BCryptHash(BCRYPT_SHA256_ALG_HANDLE, None, b, &mut sum) }.is_ok().then_some(sum)
}

/// Whether `signature`, in Base64, is the developer's for these words.
pub fn genuine(words: &str, signature: &str) -> bool {
    verify(KEY, words, signature)
}
fn verify(key: &str, words: &str, signature: &str) -> bool {
    let (Some(key), Some(signature), Some(sum)) = (unbase64(key), unbase64(signature), digest(words.as_bytes())) else { return false };
    if key.len() != 64 || signature.len() != 64 {
        return false;
    }
    let mut blob = [BCRYPT_ECDSA_PUBLIC_P256_MAGIC.to_le_bytes(), 32u32.to_le_bytes()].concat();
    blob.extend(key);
    unsafe {
        let mut h = BCRYPT_KEY_HANDLE::default();
        if BCryptImportKeyPair(BCRYPT_ECDSA_P256_ALG_HANDLE, None, w!("ECCPUBLICBLOB"), &mut h, &blob, 0).is_err() {
            return false;
        }
        let ok = BCryptVerifySignature(h, None, &sum, &signature, BCRYPT_FLAGS(0)).is_ok();
        let _ = BCryptDestroyKey(h);
        ok
    }
}

fn unbase64(s: &str) -> Option<Vec<u8>> {
    let s = s.trim_end();
    let bare = s.trim_end_matches('=');
    if s.len() % 4 != 0 || s.len() - bare.len() > 2 {
        return None;
    }
    let (mut out, mut bits, mut n) = (vec![], 0u32, 0);
    for c in bare.bytes() {
        let v = match c {
            b'A'..=b'Z' => c - b'A',
            b'a'..=b'z' => c - b'a' + 26,
            b'0'..=b'9' => c - b'0' + 52,
            b'+' => 62,
            b'/' => 63,
            _ => return None,
        };
        bits = bits << 6 | v as u32;
        n += 6;
        if n >= 8 {
            n -= 8;
            out.push((bits >> n) as u8);
        }
    }
    Some(out)
}

#[cfg(test)]
mod tests {
    use super::*;
    // A key made for this test alone.
    const TRIAL: &str = "4GZh0yIf/z4Rla+s8HVDBCAECWwZdkISoWob37AMfgnt7FEhCobe/gOwkOBT3SZJbqcj496MWnCzVqr+Llvh4Q==";
    const SIGNED: &str = "suJ8aQZy/vxN0jByC4GX4jVP2R0RcBpZcJzxw55UAfXGpKM3vpI+QqzV9xBX14Aff/+B2xKIOveMP6D/F0fBhA==";

    #[test]
    fn a_sum() {
        assert_eq!(sha256(b"abc"), "ba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad");
    }
    #[test]
    fn only_these_words_with_this_key() {
        let words = format!("Deck release\nBarDeck\n0.1.0\nBarDeck-win-x64.exe\n{}\n", "ab".repeat(32));
        assert!(verify(TRIAL, &words, SIGNED) && verify(TRIAL, &words, &format!("{SIGNED}\r\n")));
        assert!(!verify(TRIAL, &words.replace("0.1.0", "0.1.1"), SIGNED));
        assert!(!verify(KEY, &words, SIGNED) && !genuine(&words, SIGNED));
        for bad in ["", "abc", "no signature at all", &SIGNED[4..], &SIGNED.replace('s', "t")] {
            assert!(!verify(TRIAL, &words, bad), "{bad}");
        }
    }
    #[test]
    fn letters_to_bytes() {
        assert_eq!(unbase64("TWFu").as_deref(), Some(&b"Man"[..]));
        assert_eq!(unbase64("TWE=\r\n").as_deref(), Some(&b"Ma"[..]));
        assert_eq!(unbase64("TQ==").as_deref(), Some(&b"M"[..]));
        assert_eq!((unbase64("T"), unbase64("TW*u"), unbase64("TQ=x")), (None, None, None));
        assert_eq!(unbase64(KEY).map(|k| k.len()), Some(64));
    }
}
