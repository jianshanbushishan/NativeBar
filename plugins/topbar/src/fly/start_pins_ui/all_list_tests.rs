use super::*;
use crate::start_index::profile_for;
use all_list::{AllListEntry, layout_all_list};

const SAMPLE_ZH_APPS: &[&str] = &["哔哩哔哩", "抖音", "控制面板", "命令提示符", "设置", "WeChat", "微信"];
const EXPECTED_ZH_BUCKETS: &[&str] = &["B", "D", "K", "M", "S", "W"];

fn sample_entries(buckets: &[String]) -> Vec<AllListEntry<'_>> {
    buckets.iter().enumerate().map(|(idx, bucket)| AllListEntry { idx, bucket, is_open_folder_child: false }).collect()
}

fn letter_headers(nodes: &[StartNode]) -> Vec<&str> {
    nodes
        .iter()
        .filter_map(|n| match n {
            StartNode::LetterHeader { label, .. } => Some(label.as_str()),
            _ => None,
        })
        .collect()
}

#[test]
fn chinese_apps_share_pinyin_headings_with_latin_apps() {
    let buckets = SAMPLE_ZH_APPS.iter().map(|s| profile_for("zh-CN").letter_bucket(s)).collect::<Vec<_>>();
    let entries = sample_entries(&buckets);
    let mut nodes = Vec::new();
    layout_all_list(&entries, 560, 0, 12, &mut nodes);

    let headers = letter_headers(&nodes);
    assert_eq!(headers, EXPECTED_ZH_BUCKETS);

    let (present, extra) = letters::collect_letter_buckets(&nodes);
    assert!(headers.iter().all(|&label| present.contains(label)));
    assert!(extra.is_empty());
}

#[test]
fn grouped_list_and_grid_share_pinyin_headings_for_chinese_apps() {
    let buckets = SAMPLE_ZH_APPS.iter().map(|s| profile_for("zh-CN").letter_bucket(s)).collect::<Vec<_>>();
    let entries = sample_entries(&buckets);
    let zh = profile_for("zh-CN");

    let (list_nodes, list_sections, _) = grouped_list_nodes(&entries, 532, 0, 12);
    assert_eq!(letter_headers(&list_nodes), EXPECTED_ZH_BUCKETS);
    let list_section_labels: Vec<&str> = list_sections.iter().map(|(label, _)| label.as_str()).collect();
    assert_eq!(list_section_labels, EXPECTED_ZH_BUCKETS);
    let (list_present, list_extra) = letters::collect_letter_buckets(&list_nodes);
    assert!(EXPECTED_ZH_BUCKETS.iter().all(|&label| list_present.contains(label)));
    assert!(list_extra.is_empty());

    let (grid_nodes, grid_sections, _) = grouped_grid_for_entries(&entries, 560, 0);
    assert_eq!(letter_headers(&grid_nodes), EXPECTED_ZH_BUCKETS);
    let grid_section_labels: Vec<&str> = grid_sections.iter().map(|(label, _)| label.as_str()).collect();
    assert_eq!(grid_section_labels, EXPECTED_ZH_BUCKETS);
    let (grid_present, grid_extra) = letters::collect_letter_buckets(&grid_nodes);
    assert!(EXPECTED_ZH_BUCKETS.iter().all(|&label| grid_present.contains(label)));
    assert!(grid_extra.is_empty());

    // Expanded folder children stay under their parent folder's pinyin section instead of spawning a new header.
    let headings = ["微软工具", "记事本"].map(|s| zh.letter_bucket(s));
    let folder_entries = [
        AllListEntry { idx: 0, bucket: &headings[0], is_open_folder_child: false },
        AllListEntry { idx: 1, bucket: &headings[1], is_open_folder_child: true },
    ];
    let (fl_nodes, _, _) = grouped_list_nodes(&folder_entries, 532, 0, 12);
    assert_eq!(letter_headers(&fl_nodes), ["W"]);
    let (fg_nodes, _, _) = grouped_grid_for_entries(&folder_entries, 560, 0);
    assert_eq!(letter_headers(&fg_nodes), ["W"]);
}

#[test]
fn all_apps_keeps_native_headings_outside_pinyin() {
    let zh = profile_for("zh-CN");
    assert_eq!(zh.letter_bucket("  微信"), "W");
    assert_eq!(zh.letter_bucket("重庆银行"), "C");
    assert_eq!(zh.letter_bucket("厦门航空"), "X");
    assert_eq!(zh.letter_bucket("123云盘"), "#");
    assert_eq!(zh.letter_bucket("Яндекс"), "Я");
    assert_eq!(profile_for("ja-JP").letter_bucket("設定"), "設");

    let headings = [profile_for("ja-JP").letter_bucket("設定")];
    let ja_entries = sample_entries(&headings);
    let (ja_list, _, _) = grouped_list_nodes(&ja_entries, 532, 0, 12);
    assert_eq!(letter_headers(&ja_list), ["設"]);
    let (ja_grid, _, _) = grouped_grid_for_entries(&ja_entries, 560, 0);
    assert_eq!(letter_headers(&ja_grid), ["設"]);
}
