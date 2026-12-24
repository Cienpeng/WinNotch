use super::*;

#[test]
fn classifies_hex_and_rgb_colors() {
    assert_eq!(
        classify_text(" #ff8800 "),
        Classification {
            kind: ContentKind::Color,
            color_rgba: Some([255, 136, 0, 255]),
        }
    );
    assert_eq!(
        classify_text("#abc"),
        Classification {
            kind: ContentKind::Color,
            color_rgba: Some([0xaa, 0xbb, 0xcc, 255]),
        }
    );
    assert_eq!(
        classify_text("#11223380"),
        Classification {
            kind: ContentKind::Color,
            color_rgba: Some([0x11, 0x22, 0x33, 0x80]),
        }
    );
    assert_eq!(
        classify_text("rgba(255, 0, 128, 0.5)"),
        Classification {
            kind: ContentKind::Color,
            color_rgba: Some([255, 0, 128, 128]),
        }
    );
    assert_eq!(
        classify_text("rgb(10 20 30 / 50%)"),
        Classification {
            kind: ContentKind::Color,
            color_rgba: Some([10, 20, 30, 128]),
        }
    );
    assert_eq!(classify_text("rgb(300, 0, 0)").kind, ContentKind::Text);
    assert_eq!(classify_text("#issue-123").kind, ContentKind::Text);
}

#[test]
fn classifies_http_and_https_links() {
    assert_eq!(
        classify_text("https://example.com/path?a=1#frag").kind,
        ContentKind::Link
    );
    assert_eq!(
        classify_text("HTTP://localhost:3000/api").kind,
        ContentKind::Link
    );
    assert_eq!(
        classify_text("https://a.com https://b.com").kind,
        ContentKind::Text
    );
    assert_eq!(classify_text("https://invalid").kind, ContentKind::Text);
}

#[test]
fn classifies_code_and_avoids_plain_prose_false_positives() {
    assert_eq!(
        classify_text("fn main() {\n    println!(\"hi\");\n}").kind,
        ContentKind::Code
    );
    assert_eq!(
        classify_text("SELECT id, name FROM users WHERE active = 1;").kind,
        ContentKind::Code
    );
    assert_eq!(classify_text("const answer = 42;").kind, ContentKind::Code);
    assert_eq!(
        classify_text("import { useState } from 'react';").kind,
        ContentKind::Code
    );
    assert_eq!(
        classify_text("{\"name\": \"WinNotch\", \"step\": 2}").kind,
        ContentKind::Code
    );
    assert_eq!(
        classify_text("  if (ready) {\n    render();\n  }").kind,
        ContentKind::Code
    );

    assert_eq!(
        classify_text("Select an option from the list below.").kind,
        ContentKind::Text
    );
    assert_eq!(
        classify_text("Let us meet at 3pm tomorrow.").kind,
        ContentKind::Text
    );
    assert_eq!(
        classify_text("Use this clipboard manager to paste fast.").kind,
        ContentKind::Text
    );
    assert_eq!(
        classify_text("今天记得买咖啡和水果").kind,
        ContentKind::Text
    );
}
