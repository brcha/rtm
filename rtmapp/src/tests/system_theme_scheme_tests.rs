use super::*;

fn nested(layers: usize, n: u32) -> Value<'static> {
    (0..layers).fold(Value::U32(n), |value, _| Value::Value(Box::new(value)))
}

#[test]
fn only_one_is_dark() {
    for layers in [0, 1, 2] {
        assert_eq!(theme_of(&nested(layers, 1)), egui::Theme::Dark, "{layers}");
        for n in [0, 2, 7] {
            assert_eq!(
                theme_of(&nested(layers, n)),
                egui::Theme::Light,
                "{layers}, {n}"
            );
        }
    }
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
