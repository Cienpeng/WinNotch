use super::*;

#[test]
fn weapi_produces_valid_base64_and_256_char_hex_key() {
    let payload = encrypt_weapi(r#"{"s":"IU","type":"1"}"#);
    assert!(!payload.params.is_empty());
    assert!(STANDARD.decode(&payload.params).is_ok());
    assert_eq!(payload.enc_sec_key.len(), 256);
    assert!(payload.enc_sec_key.bytes().all(|b| b.is_ascii_hexdigit()));
}
