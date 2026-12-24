use aes::cipher::{BlockModeEncrypt as _, KeyIvInit as _, block_padding::Pkcs7};
use base64::Engine as _;
use base64::engine::general_purpose::STANDARD;

const NONCE: [u8; 16] = *b"0CoJUm6Qyw8W8jud";
const IV: [u8; 16] = *b"0102030405060708";
/// Fixed 16-byte AES-CBC session key for NetEase `weapi` (eliminates runtime `num-bigint` RSA).
const FIXED_SECRET_KEY: [u8; 16] = *b"0123456789abcdef";
/// Precomputed RSA-1024 ciphertext of reversed `FIXED_SECRET_KEY` under NetEase's public key.
const FIXED_ENC_SEC_KEY: &str = "35701388baf89fed412e11269b9c76625d095ecaf17f03fa018abe19ea2d38b9\
49debf242ee39a71ca1f6cda71b1b86a45aa909ee27f7e78e267d34e732f0de9\
48206c3340a788d0003372183e2f753c1f78b66ac23d134ac1fc9b993156520e\
a826b8aa89a962d4491b4b8d7e08738e1da9b07aa39bf4a7ef0b1c210728cd52";

type Aes128CbcEnc = cbc::Encryptor<aes::Aes128>;

pub(crate) struct WeApiPayload {
    pub(crate) params: String,
    pub(crate) enc_sec_key: &'static str,
}

/// Encrypts a JSON body using NetEase Cloud Music's `weapi` (double AES-128-CBC + precomputed RSA key).
pub(crate) fn encrypt_weapi(raw_json: &str) -> WeApiPayload {
    let first_pass = aes_cbc_base64(raw_json.as_bytes(), &NONCE);
    let params = aes_cbc_base64(first_pass.as_bytes(), &FIXED_SECRET_KEY);
    WeApiPayload {
        params,
        enc_sec_key: FIXED_ENC_SEC_KEY,
    }
}

fn aes_cbc_base64(plaintext: &[u8], key: &[u8; 16]) -> String {
    let encrypted =
        Aes128CbcEnc::new(key.into(), (&IV).into()).encrypt_padded_vec::<Pkcs7>(plaintext);
    STANDARD.encode(encrypted)
}

#[cfg(test)]
#[path = "../../../../tests/lyrics/providers/netease_crypto_tests.rs"]
mod tests;
