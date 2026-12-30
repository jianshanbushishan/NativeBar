//! Curated offline classical Chinese poetry deck ("案头一诗") for the redesigned Start Menu.
//! Pure data and state; no network or external assets required.

use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering::Relaxed};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct Poem {
    pub(crate) lines: [&'static str; 2],
    pub(crate) dynasty: &'static str,
    pub(crate) author: &'static str,
    pub(crate) seal: &'static str,
    pub(crate) note: &'static str,
}

pub(crate) const POEMS: &[Poem] = &[
    Poem {
        lines: ["绿蚁新醅酒，红泥小火炉。", "晚来天欲雪，能饮一杯无？"],
        dynasty: "唐",
        author: "白居易 ·《问刘十九》",
        seal: "冬韵",
        note: "白描冬暮围炉邀饮，简淡二十字里自有一室融融暖意。",
    },
    Poem {
        lines: ["行到水穷处，坐看云起时。", "偶然值林叟，谈笑无还期。"],
        dynasty: "唐",
        author: "王维 ·《终南别业》",
        seal: "闲适",
        note: "于行止无碍间照见天地生机，最宜案头静心一读。",
    },
    Poem {
        lines: ["疏影横斜水清浅，", "暗香浮动月黄昏。"],
        dynasty: "宋",
        author: "林逋 ·《山园小梅》",
        seal: "暗香",
        note: "清浅水色与微茫月影交织，传神写出梅花风骨与清气。",
    },
    Poem {
        lines: ["竹杖芒鞋轻胜马，谁怕？", "一蓑烟雨任平生。"],
        dynasty: "宋",
        author: "苏轼 ·《定风波》",
        seal: "旷达",
        note: "风雨骤来仍从容徐行，是东坡最温润也最坚定的心境。",
    },
    Poem {
        lines: ["空山新雨后，天气晚来秋。", "明月松间照，清泉石上流。"],
        dynasty: "唐",
        author: "王维 ·《山居秋暝》",
        seal: "清秋",
        note: "声色静动相映成画，仿佛把山林夜色搬到窗前。",
    },
    Poem {
        lines: ["柴门闻犬吠，风雪夜归人。", "日暮苍山远，天寒白屋贫。"],
        dynasty: "唐",
        author: "刘长卿 ·《逢雪宿芙蓉山主人》",
        seal: "雪夜",
        note: "以暮雪荒山衬一灯归人，冷冽画境中藏着人间温度。",
    },
    Poem {
        lines: ["采菊东篱下，悠然见南山。", "山气日夕佳，飞鸟相与还。"],
        dynasty: "晋",
        author: "陶渊明 ·《饮酒》",
        seal: "悠然",
        note: "不求而遇的南山暮色，写尽日常里片刻抽离的自在。",
    },
    Poem {
        lines: ["春风得意马蹄疾，", "一日看尽长安花。"],
        dynasty: "唐",
        author: "孟郊 ·《登科后》",
        seal: "春风",
        note: "久积之后的轻快舒展，读来仍觉神采飞扬。",
    },
    Poem {
        lines: ["小舟从此逝，江海寄余生。", "长恨此身非我有，何时忘却营营。"],
        dynasty: "宋",
        author: "苏轼 ·《临江仙》",
        seal: "归舟",
        note: "夜饮临皋、静听江声，于忙碌尘嚣外留一叶清风。",
    },
    Poem {
        lines: ["松风吹解带，山月照弹琴。", "君问穷通理，渔歌入浦深。"],
        dynasty: "唐",
        author: "王维 ·《酬张少府》",
        seal: "松月",
        note: "松风山月、渔歌远浦，不答而答，余韵绵长。",
    },
    Poem {
        lines: ["醉后不知天在水，", "满船清梦压星河。"],
        dynasty: "元",
        author: "唐温如 ·《题龙阳县青草湖》",
        seal: "星河",
        note: "水天倒映成梦境，奇崛瑰丽而轻盈无尘。",
    },
    Poem {
        lines: ["晚风庭院落梅初，淡云来往月疏疏。", "玉鸭熏炉闲瑞脑，朱樱斗帐掩流苏。"],
        dynasty: "宋",
        author: "李清照 ·《浣溪沙》",
        seal: "疏月",
        note: "微风落梅、淡云疏月，一幅清雅静谧的宋代小品。",
    },
];

static INDEX: AtomicUsize = AtomicUsize::new(usize::MAX);
static SHOW_NOTE: AtomicBool = AtomicBool::new(false);

fn initial_index() -> usize {
    let (y, m, d) = unsafe {
        let mut st: windows_sys::Win32::Foundation::SYSTEMTIME = std::mem::zeroed();
        windows_sys::Win32::System::SystemInformation::GetLocalTime(&mut st);
        (st.wYear as i32, st.wMonth as u32, st.wDay as u32)
    };
    let day = crate::lunar::days_from_civil(y, m, d).rem_euclid(POEMS.len() as i32);
    day as usize
}

pub(crate) fn index() -> usize {
    let cur = INDEX.load(Relaxed);
    if cur < POEMS.len() {
        return cur;
    }
    let init = initial_index();
    let _ = INDEX.compare_exchange(usize::MAX, init, Relaxed, Relaxed);
    INDEX.load(Relaxed) % POEMS.len()
}

pub(crate) fn current() -> &'static Poem {
    &POEMS[index()]
}

pub(crate) fn next() -> &'static Poem {
    let cur = index();
    let nxt = (cur + 1) % POEMS.len();
    INDEX.store(nxt, Relaxed);
    &POEMS[nxt]
}

pub(crate) fn show_note() -> bool {
    SHOW_NOTE.load(Relaxed)
}

pub(crate) fn toggle_note() -> bool {
    let next = !SHOW_NOTE.load(Relaxed);
    SHOW_NOTE.store(next, Relaxed);
    next
}

pub(crate) fn copy_text() -> String {
    let p = current();
    format!("{}\n{}\n—— [{}] {}", p.lines[0], p.lines[1], p.dynasty, p.author)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn poems_are_well_formed_and_cycle_cleanly() {
        assert!(POEMS.len() >= 10);
        for p in POEMS {
            assert!(!p.lines[0].is_empty() && !p.lines[1].is_empty());
            assert!(!p.dynasty.is_empty() && !p.author.is_empty());
            assert_eq!(p.seal.chars().count(), 2, "seal must be 2 chars: {}", p.seal);
            assert!(!p.note.is_empty());
        }
        let first = index();
        let p2 = next();
        assert_eq!(p2, &POEMS[(first + 1) % POEMS.len()]);
        assert!(copy_text().contains(p2.author));
    }
}
