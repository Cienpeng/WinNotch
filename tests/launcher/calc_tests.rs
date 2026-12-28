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

#[test]
fn handles_thousands_separators_and_rejects_misplaced_commas() {
    assert_eq!(eval("1,000 + 2").as_deref(), Some("1002"));
    assert_eq!(eval("1,234.5 + 0.5").as_deref(), Some("1235"));
    assert_eq!(eval("1_000_000 / 2").as_deref(), Some("500000"));
    assert_eq!(eval("0xFF_FF + 1").as_deref(), Some("65536"));

    assert_eq!(eval("1 + , 2"), None);
    assert_eq!(eval(",100 + 1"), None);
    assert_eq!(eval("100, + 1"), None);
    assert_eq!(eval("1,,000 + 1"), None);
    assert_eq!(eval("1.2,3 + 1"), None);
    assert_eq!(eval("1 + _ 2"), None);
}

#[test]
fn guards_against_deep_recursion_and_oversized_inputs() {
    let deep_parens = format!("{}1+1{}", "(".repeat(100), ")".repeat(100));
    assert_eq!(eval(&deep_parens), None);

    let deep_powers = format!("{}1", "2^".repeat(100));
    assert_eq!(eval(&deep_powers), None);

    let long_unary = format!("{}1 + 2", "-".repeat(200));
    assert_eq!(eval(&long_unary).as_deref(), Some("3"));

    let oversized = format!("1{}", "+1".repeat(300));
    assert_eq!(eval(&oversized), None);
}
