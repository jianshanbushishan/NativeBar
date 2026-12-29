# WinRust 开始菜单与安装器复现实验

> 本文记录改动前的代码与实验。当前版本的修复、实测数据和复现命令见[实施与验证报告](performance-ux-results.zh.md)。

配套 [性能与体验审查](performance-ux-review.zh.md)。基线为 `ca6b844d` 加审查时工作树中的日历和通知改动。测试只比较应用索引和矩形，未启动任何应用或安装器。以下为 Windows PowerShell 7、Python 3、Rust 1.100.1 MSVC 下的做法，要求已缓存 Cargo.lock 对应的依赖。只在受信任的本地工作副本运行。

## 1. 建立隔离副本

在项目根目录用同一 PowerShell 会话执行。只复制 Git 跟踪的当前文件和构建需要的两个本地 payload。后续修改仅针对新建的副本。结束后可保留输出用于对比。

```powershell
$ErrorActionPreference = 'Stop'
$dir = Join-Path (Get-Location) ("target/review-" + [guid]::NewGuid().ToString("N"))
New-Item -ItemType Directory -Path "$dir/user" -Force | Out-Null
@'
from pathlib import Path
import shutil, subprocess, sys
root = Path(sys.argv[1])
names = subprocess.check_output(["git","ls-files","-z"]).decode().split("\0")
for name in names + ["payload/topbar.exe", "payload/reshell.exe"]:
    if name and Path(name).is_file():
        out = root / name
        out.parent.mkdir(parents=True,exist_ok=True)
        shutil.copyfile(name,out)
'@ | python -X utf8 - $dir
if ($LASTEXITCODE) { throw '复制失败' }
```

## 2. 比较同一视口的点击区域

下段把一个临时测试追加到副本。隔离目录中没有 `start-menu.txt`，默认列表和首字母分组生效。

```powershell
@'

#[cfg(test)]
#[test]
fn audit_start_hit() {
    use std::hint::black_box;
    use std::time::Instant;
    SCALE.set(1.0);
    BAR_ROOM.set(640);
    lock_pins().items.clear();
    let load = |mut names: Vec<String>| {
        names.sort_unstable_by(|a,b| crate::start_index::compare_names(a,b));
        *lock_apps() = names.iter().map(|name|
            AppEntry::new(name.clone(), wide(&format!(r"C:\Apps\{name}.lnk")), false)
        ).collect();
        APPS_GEN.fetch_add(1, Release);
        names
    };
    let names = load(vec!["Éclair".into(), "Zulu".into()]);
    let shown = start_layout(size(Kind::Start).0).filtered;
    let action = filtered();
    eprintln!("locale={} catalog={names:?} display={shown:?} action={action:?}",
        crate::start_index::system_locale());
    for n in [100, 500, 2000] {
        let bases = ["Alpha","Bravo","微信","钉钉","Excel","Zulu","Éclair","重庆银行"];
        load((0..n).map(|i| format!("{}-{i:04}", bases[i%8])).collect());
        let snapshot = rects(Kind::Start);
        let hits: Vec<_> = snapshot.iter().filter(|(_,a)| matches!(a, Act::App(_)))
            .map(|(r,_)| ((r.left+r.right)/2, (r.top+r.bottom)/2)).collect();
        assert!(!hits.is_empty());
        let cached = |x,y| black_box(&snapshot).iter().rev()
            .find(|(r,_)| x >= r.left && x < r.right && y >= r.top && y < r.bottom)
            .copied();
        for &(x,y) in &hits {
            assert!(act_at(Kind::Start,x,y).map(|h| h.1) == cached(x,y).map(|h| h.1));
        }
        for period in [1, 10, 100, 250] {
            let mut samples = Vec::new();
            for _ in 0..21 {
                let start = Instant::now();
                let mut table = Vec::new();
                for i in 0..500 {
                    let (x,y) = black_box(hits[i%hits.len()]);
                    let hit = if period == 1 { act_at(Kind::Start,x,y) } else {
                        if i % period == 0 { table = rects(Kind::Start); }
                        black_box(&table).iter().rev()
                            .find(|(r,_)| x >= r.left && x < r.right && y >= r.top && y < r.bottom)
                            .copied()
                    };
                    black_box(hit);
                }
                drop(table);
                samples.push(start.elapsed().as_nanos() / 500);
            }
            samples.sort_unstable();
            eprintln!("apps={n} period={period} ns/hit median={} p95_batch={}",samples[10],samples[19]);
        }
    }
}
'@ | Add-Content -Encoding utf8 "$dir/plugins/topbar/src/fly/start_pins_ui/letters.rs"
$oldAppData = $env:APPDATA
try {
    $env:APPDATA = "$dir/user"
    cargo test --offline --locked --release --manifest-path "$dir/Cargo.toml" -p topbar --bin topbar audit_start_hit -- --nocapture --test-threads=1
    if ($LASTEXITCODE) { throw '开始菜单实验失败' }
} finally {
    $env:APPDATA = $oldAppData
}
```

- `zh-CN` 下，审查版本输出 `catalog=["Éclair", "Zulu"] display=[1, 0] action=[0, 1]`。修复后预期显示和动作映射相同。此处打印差异，没有断言两者相同。不会执行启动操作。
- `period=1` 调用现有 `act_at`，其余周期在每批第一个事件及每隔指定次数调用现有 `rects`，其余事件沿用相同的逆序矩形查找。命中表只验证了可见应用行中心点的动作枚举，不证明动作指向正确应用。测试不包括消息派发、绘制、图标加载、切换滚动位置或实际缓存失效判断。
- 每一组 21 批，每批 500 次，输出单位为每批总纳秒数除以 500，取排序后的第 11 和第 20 个样本。比较中位数时用相同应用数的 `period=1` 除以候选值。切勿把批均值的 P95 当作单次事件尾延迟。可改变测量顺序并重复多轮检查噪声。

## 3. 复现安装器小窗重叠

原测试只验证 900×680 逻辑像素的等比缩放。仅替换测试画布的宽高，保留原来的主题、文案样本和断言。

```powershell
$file = "$dir/src/ui/hub_tests.rs"
(Get-Content -Raw -Encoding utf8 $file).Replace("HUB_W as f32","760.0_f32").Replace("HUB_H as f32","560.0_f32") |
    Set-Content -Encoding utf8 $file
$oldAppData = $env:APPDATA
try {
    $env:APPDATA = "$dir/user"
    cargo test --offline --locked --release --manifest-path "$dir/Cargo.toml" -p plugin-launcher --test installer-hub-ui
} finally {
    $env:APPDATA = $oldAppData
}
```

审查版本预期在 `fresh-audit / Win11Dark / hc=false / scale=1` 的交互区域不重叠断言处失败，控件编号 121、500。改动仅影响实验副本，原始工作区的测试仍可通过。改版后把该尺寸作为新增用例，保留原测试尺寸。
