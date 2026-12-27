//! Bar settings: local version and icon licenses (offline).

use super::*;
use winrust_common::install;

pub(super) const SECTION: usize = 9;

pub(super) fn rows() -> Vec<Row> {
    let version = install::installed_version().unwrap_or_else(|| "-".into());
    let copied = t!("Скопировано", "Copied", ar: "نُسخ", ja: "コピーしました", pt: "Copiado", zh: "已复制", es: "Copiado", de: "Kopiert", fr: "Copié", tr: "Kopyalandı", tw: "已複製", ko: "복사됨", uk: "Скопійовано", pl: "Skopiowano");
    vec![
        head("WinRust"),
        Row::new(t!("Установленная версия", "Installed version", ar: "الإصدار المثبّت", ja: "インストール済みバージョン", pt: "Versão instalada", zh: "已安装版本", es: "Versión instalada", de: "Installierte Version", fr: "Version installée", tr: "Kurulu sürüm", tw: "已安裝版本", ko: "설치된 버전", uk: "Встановлена версія", pl: "Zainstalowana wersja"), Kind::Action, {
            let version = version.clone();
            move |_| if unsafe { crate::shared::set_clip_text(WIN.get(), &version) } { COPIED.set(Some(0)) }
        }).hint(if COPIED.get() == Some(0) { copied } else { &version }),
        Row::new(t!("Скопировать лицензии значков", "Copy icon licenses", ar: "نسخ تراخيص الأيقونات", ja: "アイコンのライセンスをコピー", pt: "Copiar licenças dos ícones", zh: "复制图标许可证", es: "Copiar licencias de iconos", de: "Symbollizenzen kopieren", fr: "Copier les licences des icônes", tr: "Simge lisanslarını kopyala", tw: "複製圖示授權", ko: "아이콘 라이선스 복사", uk: "Скопіювати ліцензії значків", pl: "Kopiuj licencje ikon"), Kind::Action, |_| {
            if unsafe { crate::shared::set_clip_text(WIN.get(), include_str!("../status/system-icons-NOTICES.txt")) } { COPIED.set(Some(1)) }
        }).hint(if COPIED.get() == Some(1) { copied } else { "" }),
    ]
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_section_is_the_last_one() {
        assert_eq!(sections().len(), SECTION + 1);
        assert_eq!(rows().iter().filter(|r| r.live()).count(), 2);
    }
}
