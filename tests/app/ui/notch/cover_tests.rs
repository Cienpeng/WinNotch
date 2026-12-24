use super::*;

#[test]
fn hash_bytes_is_deterministic() {
    assert_eq!(hash_bytes(b"cover"), hash_bytes(b"cover"));
    assert_ne!(hash_bytes(b"cover1"), hash_bytes(b"cover2"));
}
