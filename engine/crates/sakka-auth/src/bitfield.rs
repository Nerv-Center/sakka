//! Compact bitmask operations for per-post access control.
//!
//! Each bit position maps to a post's `bit_index`. Bit 0 is the LSB of byte 0.
//! The bitmask grows automatically when setting bits beyond current length.

/// Return `true` if bit `idx` is set in `mask`.
pub fn has_bit(mask: &[u8], idx: u32) -> bool {
    let byte = (idx / 8) as usize;
    if byte >= mask.len() {
        return false;
    }
    mask[byte] & (1 << (idx % 8)) != 0
}

/// Return a new mask with bit `idx` set. Grows the vec if needed.
pub fn set_bit(mask: &[u8], idx: u32) -> Vec<u8> {
    let byte = (idx / 8) as usize;
    let mut out = mask.to_vec();
    if byte >= out.len() {
        out.resize(byte + 1, 0);
    }
    out[byte] |= 1 << (idx % 8);
    out
}

/// Return a new mask with bit `idx` cleared. Trims trailing zero bytes.
pub fn clear_bit(mask: &[u8], idx: u32) -> Vec<u8> {
    let byte = (idx / 8) as usize;
    if byte >= mask.len() {
        return mask.to_vec();
    }
    let mut out = mask.to_vec();
    out[byte] &= !(1 << (idx % 8));
    while out.last() == Some(&0) {
        out.pop();
    }
    out
}

/// Count how many bits are set (popcount).
pub fn count_bits(mask: &[u8]) -> u32 {
    mask.iter().map(|b| b.count_ones()).sum()
}

/// List all set bit indices, sorted ascending.
pub fn set_indices(mask: &[u8]) -> Vec<u32> {
    let mut out = Vec::new();
    for (i, &byte) in mask.iter().enumerate() {
        if byte == 0 {
            continue;
        }
        for bit in 0..8u32 {
            if byte & (1 << bit) != 0 {
                out.push(i as u32 * 8 + bit);
            }
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn empty_mask_has_no_bits() {
        assert!(!has_bit(&[], 0));
        assert!(!has_bit(&[], 100));
    }

    #[test]
    fn set_and_check_bit_zero() {
        let m = set_bit(&[], 0);
        assert!(has_bit(&m, 0));
        assert!(!has_bit(&m, 1));
    }

    #[test]
    fn set_and_check_bit_seven() {
        let m = set_bit(&[], 7);
        assert!(has_bit(&m, 7));
        assert_eq!(m.len(), 1);
    }

    #[test]
    fn set_bit_beyond_current_length_grows_mask() {
        let m = set_bit(&[], 16);
        assert_eq!(m.len(), 3);
    }

    #[test]
    fn set_multiple_bits() {
        let m = set_bit(&set_bit(&set_bit(&[], 0), 5), 100);
        assert!(has_bit(&m, 0));
        assert!(has_bit(&m, 5));
        assert!(has_bit(&m, 100));
        assert!(!has_bit(&m, 1));
        assert!(!has_bit(&m, 99));
    }

    #[test]
    fn clear_bit_works() {
        let m = set_bit(&[], 3);
        let m = clear_bit(&m, 3);
        assert!(!has_bit(&m, 3));
    }

    #[test]
    fn clear_bit_on_empty_is_noop() {
        let m = clear_bit(&[], 5);
        assert!(m.is_empty());
    }

    #[test]
    fn clear_bit_preserves_other_bits() {
        let m = set_bit(&set_bit(&[], 2), 3);
        let m = clear_bit(&m, 2);
        assert!(!has_bit(&m, 2));
        assert!(has_bit(&m, 3));
    }

    #[test]
    fn count_bits_empty() {
        assert_eq!(count_bits(&[]), 0);
    }

    #[test]
    fn count_bits_several() {
        let m = set_bit(&set_bit(&set_bit(&[], 0), 7), 8);
        assert_eq!(count_bits(&m), 3);
    }

    #[test]
    fn set_indices_returns_sorted_list() {
        let m = set_bit(&set_bit(&set_bit(&[], 10), 2), 5);
        assert_eq!(set_indices(&m), vec![2, 5, 10]);
    }

    #[test]
    fn set_indices_empty() {
        assert_eq!(set_indices(&[]), Vec::<u32>::new());
    }

    #[test]
    fn set_bit_is_idempotent() {
        let m1 = set_bit(&[], 42);
        let m2 = set_bit(&m1, 42);
        assert_eq!(m1, m2);
    }

    #[test]
    fn large_bit_index() {
        let m = set_bit(&[], 9999);
        assert!(has_bit(&m, 9999));
        // 9999 / 8 = 1249 (byte index), so length is 1250
        assert_eq!(m.len(), 1250);
    }
}
