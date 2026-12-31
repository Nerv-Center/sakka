//! P-256 ECDSA signatures from one fixed test key and one fixed nonce, so a
//! test can answer a real WebAuthn assertion without an authenticator. The
//! same key and arithmetic as the admission harness signer, which is private
//! to its module.
//!
//! With the nonce fixed, `r` and `k⁻¹` are constants computed offline, and a
//! signature needs only `s = k⁻¹ (z + r·d) mod n`. Reusing a nonce reveals the
//! private key to anyone holding two signatures; that is acceptable for a test
//! key and nothing else.

use sha2::{Digest, Sha256};

/// Public key coordinates of the test key.
pub(super) const PUBLIC_X: &str =
    "0a042d1cb8a887a2fb154357547d357ff714d070ad6c6fedccab099190d3bf11";
pub(super) const PUBLIC_Y: &str =
    "6d8e0358a99b4c6b7ad4f304965813a32b77c528bd605777fa675842d6a97c69";
/// `r`, the x coordinate of `k·G` reduced mod `n`.
const R: &str = "c0d506f10f9689a1e797994bae32dc7c5fc855cdae46bad777160d23df8acddf";
/// `k⁻¹ mod n`.
const K_INV: &str = "5f2fc48d04333840d21e24f8ec52baa4c3b4b751536225abfb8dca8a23490cab";
/// `r·d mod n`.
const R_D: &str = "6fd80d04deca28437445626d57f09eb41f7342b77497123e80c8fc4e11f04a0e";
/// The order of the P-256 base point.
const N: &str = "ffffffff00000000ffffffffffffffffbce6faada7179e84f3b9cac2fc632551";

/// 256-bit unsigned integer, least significant limb first.
type U256 = [u64; 4];

pub(super) fn hex32(hex: &str) -> [u8; 32] {
    let mut out = [0u8; 32];
    for (i, byte) in out.iter_mut().enumerate() {
        *byte = u8::from_str_radix(&hex[2 * i..2 * i + 2], 16).unwrap();
    }
    out
}

fn from_be(bytes: &[u8; 32]) -> U256 {
    let mut limbs = [0u64; 4];
    for (i, limb) in limbs.iter_mut().enumerate() {
        let start = 32 - 8 * (i + 1);
        *limb = u64::from_be_bytes(bytes[start..start + 8].try_into().unwrap());
    }
    limbs
}

fn to_be(limbs: &U256) -> [u8; 32] {
    let mut out = [0u8; 32];
    for (i, limb) in limbs.iter().enumerate() {
        let start = 32 - 8 * (i + 1);
        out[start..start + 8].copy_from_slice(&limb.to_be_bytes());
    }
    out
}

fn at_least(a: &U256, b: &U256) -> bool {
    for i in (0..4).rev() {
        if a[i] != b[i] {
            return a[i] > b[i];
        }
    }
    true
}

fn wrapping_sub(a: &U256, b: &U256) -> U256 {
    let mut out = [0u64; 4];
    let mut borrow = false;
    for i in 0..4 {
        let (d1, b1) = a[i].overflowing_sub(b[i]);
        let (d2, b2) = d1.overflowing_sub(u64::from(borrow));
        out[i] = d2;
        borrow = b1 || b2;
    }
    out
}

/// `(a + b) mod n` for `a, b < n`.
fn add_mod(a: &U256, b: &U256, n: &U256) -> U256 {
    let mut sum = [0u64; 4];
    let mut carry = false;
    for i in 0..4 {
        let (s1, c1) = a[i].overflowing_add(b[i]);
        let (s2, c2) = s1.overflowing_add(u64::from(carry));
        sum[i] = s2;
        carry = c1 || c2;
    }
    if carry || at_least(&sum, n) {
        wrapping_sub(&sum, n)
    } else {
        sum
    }
}

/// `(a · b) mod n` for `a, b < n`, by doubling and adding over the bits of `a`.
fn mul_mod(a: &U256, b: &U256, n: &U256) -> U256 {
    let mut acc = [0u64; 4];
    for bit in (0..256).rev() {
        acc = add_mod(&acc, &acc, n);
        if (a[bit / 64] >> (bit % 64)) & 1 == 1 {
            acc = add_mod(&acc, b, n);
        }
    }
    acc
}

fn der_integer(value: &[u8; 32]) -> Vec<u8> {
    let first = value.iter().position(|&b| b != 0).unwrap_or(31);
    let mut digits = value[first..].to_vec();
    if digits[0] & 0x80 != 0 {
        digits.insert(0, 0);
    }
    let mut out = vec![0x02, digits.len() as u8];
    out.extend(digits);
    out
}

/// DER-encoded ECDSA P-256 signature of SHA-256(`message`) by the test key.
pub(super) fn sign(message: &[u8]) -> Vec<u8> {
    let n = from_be(&hex32(N));
    let digest: [u8; 32] = Sha256::digest(message).into();
    let mut z = from_be(&digest);
    if at_least(&z, &n) {
        z = wrapping_sub(&z, &n);
    }
    let s = mul_mod(
        &from_be(&hex32(K_INV)),
        &add_mod(&z, &from_be(&hex32(R_D)), &n),
        &n,
    );
    let r = der_integer(&hex32(R));
    let s = der_integer(&to_be(&s));
    let mut out = vec![0x30, (r.len() + s.len()) as u8];
    out.extend(r);
    out.extend(s);
    out
}

#[test]
fn signature_matches_the_offline_reference() {
    let signature = sign(b"m");
    let expected_s = hex32("ab1646dd88afb1d434100e9d6efd7ae77458f3e43a5041e828328b51d94d4f08");
    assert!(signature.ends_with(&expected_s), "{:02x?}", signature);
}
