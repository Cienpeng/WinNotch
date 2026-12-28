use super::*;
use crate::providers::qq_des::MODE_ENCRYPT;
use flate2::{Compression, write::ZlibEncoder};
use std::io::Write as _;

#[test]
fn custom_qq_triple_des_and_zlib_roundtrip_and_xml_extract_work() {
    let sample_xml = r#"<QrcInfos><LyricInfo><Lyric_1 LyricType="1" LyricContent="[1000,500]你(1000,250)好(1250,250)"/></LyricInfo></QrcInfos>"#;
    let mut encoder = ZlibEncoder::new(Vec::new(), Compression::default());
    encoder
        .write_all(sample_xml.as_bytes())
        .expect("zlib write");
    let mut compressed = encoder.finish().expect("zlib finish");
    let pad = (8 - (compressed.len() % 8)) % 8;
    compressed.resize(compressed.len() + pad, 0);

    let mut enc_sched = [[[0u8; 6]; 16]; 3];
    triple_des_key_setup(QQ_KEY, &mut enc_sched, MODE_ENCRYPT);
    let mut hex = String::with_capacity(compressed.len() * 2);
    for chunk in compressed.as_chunks::<8>().0 {
        let mut out = [0u8; 8];
        triple_des_crypt(chunk, &mut out, &enc_sched);
        for b in out {
            hex.push_str(&format!("{b:02X}"));
        }
    }

    let decrypted = decrypt_qrc_hex(&hex).expect("QRC decrypts cleanly");
    assert!(decrypted.contains("LyricContent="));
    assert_eq!(
        extract_qrc_lyric_content(&decrypted),
        "[1000,500]你(1000,250)好(1250,250)"
    );

    let wrapped = r#"<lyric><content type="file" mime="file"><![CDATA[DEADBEEF]]></content><contentts type="file"><![CDATA[CAFEBABE]]></contentts><empty/></lyric>"#;
    assert_eq!(
        extract_xml_tag_text(wrapped, "content").as_deref(),
        Some("DEADBEEF")
    );
    assert_eq!(
        extract_xml_tag_text(wrapped, "contentts").as_deref(),
        Some("CAFEBABE")
    );
    assert_eq!(extract_xml_tag_text(wrapped, "empty"), None);

    let encoded = STANDARD.encode("[00:10.00]It&apos;s fine&#39;s");
    assert_eq!(
        decode_base64_lyric(&encoded).as_deref(),
        Some("[00:10.00]It's fine's")
    );
}

#[test]
fn rejects_oversized_qrc_zlib_bomb() {
    // 3 MiB of zeroes compresses tiny under zlib, exercising the inflated output cap.
    let bomb = vec![b'A'; 3 * 1024 * 1024];
    let mut encoder = ZlibEncoder::new(Vec::new(), Compression::best());
    encoder.write_all(&bomb).expect("zlib write");
    let mut compressed = encoder.finish().expect("zlib finish");
    let pad = (8 - (compressed.len() % 8)) % 8;
    compressed.resize(compressed.len() + pad, 0);

    let mut enc_sched = [[[0u8; 6]; 16]; 3];
    triple_des_key_setup(QQ_KEY, &mut enc_sched, MODE_ENCRYPT);
    let mut hex = String::with_capacity(compressed.len() * 2);
    for chunk in compressed.as_chunks::<8>().0 {
        let mut out = [0u8; 8];
        triple_des_crypt(chunk, &mut out, &enc_sched);
        for b in out {
            hex.push_str(&format!("{b:02X}"));
        }
    }

    assert!(decrypt_qrc_hex(&hex).is_err());
}
