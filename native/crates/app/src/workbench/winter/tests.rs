use super::*;
use gpui::{WindowVisibility, px, size};

fn full() -> Geometry {
    Geometry {
        width: 1440.,
        height: 900.,
        title: 65.,
        status: 28.,
        rail: Some([0., 65., 62., 807.]),
        side: Some([62., 65., 246., 807.]),
        editor: Some([308., 65., 1132., 598.]),
        panel: Some([308., 663., 1132., 209.]),
        auxiliary: None,
    }
}

fn total(sky: &Sky) -> f32 {
    sky.banks.iter().map(|b| b.heights.iter().sum::<f32>()).sum()
}

#[test]
fn snowfall_is_bounded_and_each_visible_surface_receives_new_snow() {
    let mut sky = Sky::default();
    sky.layout(full());
    assert_eq!(sky.banks.len(), 29);
    assert_eq!(sky.flakes.len(), 352);
    for bank in &mut sky.banks { bank.heights.fill(0.); }
    for _ in 0..1800 {
        sky.advance(1. / 30., Breeze::default());
    }
    assert!(sky.banks.iter().all(|bank| bank.heights.iter().all(|d| *d >= 0. && *d <= 7.7)));
    assert!(sky.banks.iter().filter(|bank| bank.heights.iter().any(|d| *d > 0.)).count() >= 24);
    let mut huge = full();
    huge.width = 7680.;
    huge.height = 4320.;
    sky.layout(huge);
    assert!(sky.flakes.len() <= 440);
    assert!(sky.banks.iter().all(|b| b.heights.len() <= 241));
}

#[test]
fn moving_pointer_dislodges_snow_and_a_hidden_panel_disappears() {
    let mut sky = Sky::default();
    sky.layout(full());
    let mut breeze = Breeze::default();
    let mut scattered = false;
    let before = total(&sky);
    for i in 0..48 {
        breeze.track(Some([310. + i as f32 * 24., 662.]), 1. / 30.);
        sky.advance(1. / 30., breeze);
        scattered |= !sky.dust.is_empty();
        assert!(sky.dust.len() <= 80);
    }
    assert!(scattered);
    assert!(total(&sky) < before);
    let n = sky.banks.len();
    sky.layout(Geometry { panel: None, ..full() });
    assert_eq!(sky.banks.len(), n - 4);
    assert!(sky.banks.iter().all(|b| b.y != 663.));
    for _ in 0..30 { sky.advance(1. / 30., Breeze::default()); }
    assert!(sky.dust.is_empty());
}

#[test]
fn pointer_pushes_flakes_and_animates_decorations_independently() {
    let mut sky = Sky::default();
    sky.layout(full());
    let mut still = Sky::default();
    still.layout(full());
    let mut breeze = Breeze::default();
    let mut decor = paint::Decor::default();
    breeze.track(Some([1050., 32.]), 1. / 30.);
    breeze.track(Some([1088., 33.]), 1. / 30.);
    sky.advance(1. / 30., breeze);
    still.advance(1. / 30., Breeze::default());
    assert!(sky.flakes.iter().zip(still.flakes).any(|(a, b)| a.x != b.x));
    assert!(decor.advance(1. / 30., breeze, full()));
    for _ in 0..240 { decor.advance(1. / 30., Breeze::default(), full()); }
    assert!(!decor.advance(1. / 30., Breeze::default(), full()));
}

#[gpui::test]
fn visibility_reduced_motion_and_user_preference_are_distinct(cx: &mut gpui::TestAppContext) {
    let (layer, cx) = cx.add_window_view(|window, cx| {
        let mut layer = Layer::new(window, cx);
        layer.geometry = full();
        layer.configure(true, false);
        layer
    });
    let draw = |cx: &mut gpui::VisualTestContext| cx.update(|window, cx| drop(window.draw(cx)));
    cx.simulate_resize(size(px(1440.), px(900.)));
    draw(cx);
    layer.read_with(cx, |l, _| assert!(l.pending.is_some() && l.sky.is_some()));
    cx.simulate_visibility_change(WindowVisibility::Hidden);
    layer.read_with(cx, |l, _| assert!(l.pending.is_none() && l.sky.is_some()));
    cx.simulate_visibility_change(WindowVisibility::Visible);
    draw(cx);
    layer.update(cx, |l, cx| {
        assert!(l.pending.is_some());
        l.configure(true, true);
        assert!(l.sky.is_some() && l.pending.is_none());
        l.configure(false, true);
        assert!(l.sky.is_none());
        l.configure(false, false);
        cx.notify();
    });
    draw(cx);
    layer.read_with(cx, |l, _| assert!(l.sky.is_none() && l.pending.is_none()));
}

#[gpui::test]
fn winter_tick_keeps_workbench_parts_cached_and_leaving_the_theme_drops_the_layer(cx: &mut gpui::TestAppContext) {
    use super::super::{part_grid::tests::{open, stores}, part_view::CachedPart};
    let (workbench, cx) = open(None, &stores(), cx);
    let draw = |cx: &mut gpui::VisualTestContext| cx.update(|window, cx| drop(window.draw(cx)));
    draw(cx);
    workbench.read_with(cx, |w, _| assert!(w.winter.layer.is_none()));
    workbench.update(cx, |w, cx| {
        w.theme.settings_id = "JDE Evergreen".into();
        w.winter.seek_ms(Some(2000));
        cx.notify();
    });
    draw(cx);
    let renders = |cx: &mut gpui::VisualTestContext| workbench.read_with(cx, |w, cx| w.part_view_entity(CachedPart::StatusBar).unwrap().read(cx).renders);
    let before = renders(cx);
    workbench.update(cx, |w, cx| {
        let layer = w.winter.layer.as_ref().unwrap();
        gpui::App::notify(cx, layer.entity_id());
    });
    draw(cx);
    assert_eq!(renders(cx), before);
    workbench.update(cx, |w, cx| {
        w.theme.settings_id = "JDE Moon Dust".into();
        cx.notify();
    });
    draw(cx);
    workbench.read_with(cx, |w, _| assert!(w.winter.layer.is_none()));
}

// Advance the real timer task on the test executor. A synthetic draw is allowed
// after each interval, but only the task itself may increment timer_wakes.
#[gpui::test]
fn idle_weather_wakeups_follow_snow_visibility_and_motion(cx: &mut gpui::TestAppContext) {
    let (layer, cx) = cx.add_window_view(|window, cx| {
        let mut layer = Layer::new(window, cx);
        layer.geometry = full();
        layer
    });
    cx.simulate_resize(size(px(1440.), px(900.)));
    let mut measure = |name, visible, snow, reduced| {
        cx.simulate_visibility_change(if visible { WindowVisibility::Visible } else { WindowVisibility::Hidden });
        let start = layer.update(cx, |layer, cx| {
            layer.configure(snow, reduced);
            cx.notify();
            layer.timer_wakes
        });
        cx.update(|window, cx| drop(window.draw(cx)));
        for _ in 0..125 {
            cx.run_until_parked();
            cx.executor().advance_clock(Duration::from_millis(32));
            cx.run_until_parked();
            cx.update(|window, cx| drop(window.draw(cx)));
        }
        let count = layer.read_with(cx, |layer, _| layer.timer_wakes - start);
        eprintln!("{name} in 4000 ms: {count} weather wakeups");
        count
    };
    assert_eq!(measure("E1-off", true, false, false), 0);
    assert_eq!(measure("E1-on", true, true, false), 125);
    assert_eq!(measure("hidden", false, true, false), 0);
    assert_eq!(measure("shown", true, true, false), 125);
    assert_eq!(measure("reduced", true, true, true), 0);
    assert_eq!(measure("cleared", true, false, false), 0);
}
