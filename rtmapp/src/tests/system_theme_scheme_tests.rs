use super::*;
use rstest::rstest;

fn nested(layers: usize, n: u32) -> Value<'static> {
    (0..layers).fold(Value::U32(n), |value, _| Value::Value(Box::new(value)))
}

#[rstest]
#[case(0, egui::Theme::Light)]
#[case(1, egui::Theme::Dark)]
#[case(2, egui::Theme::Light)]
#[case(7, egui::Theme::Light)]
fn only_one_is_dark(
    #[case] n: u32,
    #[case] expected: egui::Theme,
    #[values(0, 1, 2)] layers: usize,
) {
    assert_eq!(theme_of(&nested(layers, n)), expected, "{layers}, {n}");
}

#[test]
fn another_type_is_light() {
    assert_eq!(theme_of(&Value::from("dark")), egui::Theme::Light);
}

#[test]
fn apply_sets_what_follow_system_resolves_to() {
    let ctx = egui::Context::default();
    apply(&ctx, &nested(2, 2));
    assert_eq!(ctx.theme(), egui::Theme::Light);
    apply(&ctx, &nested(1, 1));
    assert_eq!(ctx.theme(), egui::Theme::Dark);
}
