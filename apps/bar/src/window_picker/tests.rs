use super::*;
use nativebar_ui::audit_scene;
use nativebar_common::Lang;

fn sample(n: usize, count: usize) -> Board {
    Board { generation: 0, active: 0, names: (0..n).map(|i| ["工作", "Development", "个人"][i % 3].into()).collect(),
        colors: (0..n).collect(), tasks: (0..count).map(|i| Task {
            key: ((i + 1) as HWND, 123), all: i == 2, rule: i == 1,
        }).collect() }
}

fn label(key: Window) -> String {
    ["NativeBar Studio", "Arke", "项目文档", "Terminal"][(key.0 as usize - 1) % 4].into()
}

#[test]
fn only_visible_cards_fetch_titles_and_only_changed_windows_need_an_update() {
    let m = Tokens::for_style(Style::Win11Dark, false, 1.0, 100).metrics;
    let data = sample(3, 500);
    let mut read = Vec::new();
    let mut scene = Scene::build(R::from_xywh(0, 0, 960, 604), m, Some(&data), 1, |key| {
        read.push(key);
        label(key)
    });
    assert!((1..=12).contains(&read.len()));
    let key = read[0];
    assert_eq!(data.tasks[read.len()].key, key);
    assert!(!scene.titles(&data, |k| k == data.tasks[0].key, |_| panic!("off page")));
    assert!(!scene.titles(&data, |k| k == key, label));
    assert!(scene.titles(&data, |k| k == key, |_| String::new()));
    assert_eq!(scene.tile(Hit::Card(key)).unwrap().name, format!("Window {}", read.len() + 1));
}

#[test]
fn previews_survive_label_updates_but_not_owner_area_or_visibility_changes() {
    let m = Tokens::for_style(Style::Win11Dark, false, 1.0, 100).metrics;
    let data = sample(3, 3);
    let mut scene = Scene::build(R::from_xywh(0, 0, 960, 604), m, Some(&data), 0, label);
    let mut cache = HashMap::new();
    assert!(sync_previews(&mut cache, &scene, |_, _, _| true, |_, _| Some(1)));
    assert_eq!(cache.len(), 3);
    scene.titles(&data, |_| true, |_| "changed".into());
    assert!(!sync_previews(&mut cache, &scene, |_, _, _| true, |_, _| panic!("redundant registration")));
    let [a, b, c] = std::array::from_fn(|i| data.tasks[i].key);
    cache.get_mut(&a).unwrap().0.left += 1;
    let stale = (b.0, b.1 + 1);
    let old = cache.remove(&b).unwrap();
    cache.insert(stale, old);
    assert!(sync_previews(&mut cache, &scene, |k, _, _| k != c, |k, _| (k != c).then_some(2)));
    assert_eq!(cache.len(), 2);
    assert_eq!((cache[&a].1, cache[&b].1), (2, 2));
}

#[test]
fn diagrams_tile_odd_work_areas_exactly_without_losing_screen_origin() {
    for work in [R::new(-2361, -800, -2, 307), R::new(37, 31, 1580, 900)] {
        for (i, count) in [2, 2, 2, 3, 3, 4].into_iter().enumerate() {
            let zones = scene::zones(work, i);
            assert_eq!(zones.len(), count);
            for (j, &z) in zones.iter().enumerate() {
                assert_eq!(z, z.intersect(work));
                assert!(zones[..j].iter().all(|&other| !z.intersects(other)));
            }
            assert_eq!(zones.iter().map(|r| r.w() * r.h()).sum::<i32>(), work.w() * work.h());
        }
    }
}

#[test]
fn keyboard_and_mouse_reach_every_zone_and_paged_window() {
    let m = Tokens::for_style(Style::Win11Dark, false, 1.0, 100).metrics;
    let r = R::from_xywh(0, 0, 670, 404);
    let gallery = Scene::build(r, m, None, 0, label);
    assert_eq!(gallery.arrow(gallery.first(), 1, 0), Hit::Zone(0, 1));
    assert_eq!(gallery.arrow(Hit::Zone(5, 0), 0, 1), Hit::Zone(5, 2));
    assert_eq!(gallery.arrow(Hit::Zone(4, 1), 0, 1), Hit::Zone(4, 2));
    let data = sample(9, 39);
    let mut seen = vec![];
    let pages = Scene::build(r, m, Some(&data), usize::MAX, label).pages;
    for page in 0..pages {
        let scene = Scene::build(r, m, Some(&data), page, label);
        let mut next = scene.first();
        for _ in 0..scene.tiles.len() {
            let tile = scene.tile(next).unwrap();
            let r = tile.rect;
            assert_eq!(scene.at(r.left + r.w() / 2, r.top + r.h() / 2), Some(next));
            if let Hit::Card(key) = next { seen.push(key); }
            let after = scene.step(next, true);
            assert_eq!(scene.step(after, false), next);
            next = after;
        }
        assert_eq!(next, scene.first());
    }
    assert_eq!(seen, data.tasks.iter().map(|t| t.key).collect::<Vec<_>>());
}

#[test]
fn both_pickers_pass_headless_checks_with_small_and_hidpi_work_areas() {
    for (lang, scale, hc) in [(Lang::Zh, 1.0, false), (Lang::En, 1.25, false), (Lang::Zh, 1.5, true)] {
        i18n::with_language(lang, || {
            let t = Tokens::for_style(Style::Win11Dark, hc, scale, 125);
            let m = t.metrics;
            for (width, height, data) in [(466, 336, None), (670, 404, None),
                (466, 336, Some(sample(9, 37))), (960, 604, Some(sample(3, 6))), (600, 450, Some(sample(1, 0)))] {
                let (w, h) = (m.px(width), m.px(height));
                let scene = Scene::build(R::from_xywh(0, 0, w, h), m, data.as_ref(), 0, label);
                let (frame, audit) = audit_scene(&t, w, h, |ctx| scene.draw(ctx, scene.first(), None, None, |_| false));
                assert!(audit.is_ok(), "{:?}", audit.violations);
                assert_eq!(audit.node_count, scene.tiles.len());
                if let Some(dir) = std::env::var_os("NATIVEBAR_MODE_PREVIEWS") {
                    let path = PathBuf::from(dir).join(format!("picker-{lang:?}-{width}-{hc}-{}.png", data.is_some()));
                    std::fs::write(path, frame.to_png()).unwrap();
                }
            }
        })
    }
}
