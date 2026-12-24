use super::*;

fn eval(s: &str) -> Option<String> {
    evaluate_expression(s).map(|r| r.formatted().to_owned())
}

#[test]
fn evaluates_basic_arithmetic_and_precedence() {
    assert_eq!(eval("1 + 2 * 3").as_deref(), Some("7"));
    assert_eq!(eval("(1 + 2) * 3").as_deref(), Some("9"));
    assert_eq!(eval("0.1 + 0.2").as_deref(), Some("0.3"));
    assert_eq!(eval("10 / 4").as_deref(), Some("2.5"));
    assert_eq!(eval("10 % 3").as_deref(), Some("1"));
    assert_eq!(eval("2 ^ 3 ^ 2").as_deref(), Some("512"));
    assert_eq!(eval("-2 ^ 2").as_deref(), Some("-4"));
    assert_eq!(eval("2 ^ -3").as_deref(), Some("0.125"));
    assert_eq!(eval("3 × 4 ÷ 2").as_deref(), Some("6"));
    assert_eq!(eval("（2+3）×4").as_deref(), Some("20"));
}

#[test]
fn evaluates_percentage_and_hex_literals() {
    assert_eq!(eval("200 * 15%").as_deref(), Some("30"));
    assert_eq!(eval("15% + 5%").as_deref(), Some("0.2"));
    assert_eq!(eval("50%").as_deref(), Some("0.5"));
    assert_eq!(eval("(100 + 50)%").as_deref(), Some("1.5"));
    assert_eq!(eval("0xff").as_deref(), Some("255"));
    assert_eq!(eval("0X10 + 16").as_deref(), Some("32"));
    assert_eq!(eval("0x1a * 2").as_deref(), Some("52"));
}

#[test]
fn rejects_plain_numbers_and_invalid_expressions() {
    assert_eq!(eval("123"), None);
    assert_eq!(eval("3.14"), None);
    assert_eq!(eval("-42"), None);
    assert_eq!(eval("(123)"), None);
    assert_eq!(eval("1 / 0"), None);
    assert_eq!(eval("1 % 0"), None);
    assert_eq!(eval("1 +"), None);
    assert_eq!(eval("(1 + 2"), None);
    assert_eq!(eval("0x"), None);
    assert_eq!(eval("hello"), None);
    assert_eq!(eval(""), None);
}
