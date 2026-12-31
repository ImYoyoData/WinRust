//! Oxid style rows on Personalization: open Oxid's own settings window and pick the dock's hidden look.

use crate::{note, Cmd, Op, Row};
use std::path::PathBuf;
use winrust_common::style as st;

fn hidden_label() -> &'static str {
    t!("Вид при скрытии", "When hidden", ar: "عند الإخفاء", ja: "非表示時", pt: "Quando oculto", zh: "隐藏时外观", cs: "Při skrytí", es: "Cuando está oculto", de: "Wenn ausgeblendet", fr: "Quand masquée", tr: "Gizlendiğinde", tw: "隱藏時外觀", ko: "숨겨졌을 때", uk: "Коли приховано", pl: "Po ukryciu")
}

fn hide_style_labels() -> [&'static str; 3] {
    [
        t!("Полностью скрыть", "Hide completely", ar: "إخفاء بالكامل", ja: "完全に隠す", pt: "Ocultar totalmente", zh: "完全隐藏", cs: "Zcela skrýt", es: "Ocultar por completo", de: "Vollständig ausblenden", fr: "Masquer complètement", tr: "Tamamen gizle", tw: "完全隱藏", ko: "완전히 숨기기", uk: "Повністю сховати", pl: "Ukryj całkowicie"),
        t!("Уменьшить", "Shrink", ar: "تصغير", ja: "縮小", pt: "Encolher", zh: "缩小", cs: "Zmenšit", es: "Encoger", de: "Verkleinern", fr: "Réduire", tr: "Küçült", tw: "縮小", ko: "축소", uk: "Зменшити", pl: "Zmniejsz"),
        t!("Полоска внизу", "Bottom line", ar: "خط سفلي", ja: "下端のライン", pt: "Linha inferior", zh: "底部一条线", cs: "Spodní čára", es: "Línea inferior", de: "Untere Linie", fr: "Ligne en bas", tr: "Alt çizgi", tw: "底部一條線", ko: "하단 선", uk: "Смужка внизу", pl: "Dolna linia"),
    ]
}

pub(crate) fn hide_style_choices() -> (Vec<String>, Option<usize>) {
    let cur = st::glass_cfg().hide_style.min(2) as usize;
    (hide_style_labels().iter().map(|s| s.to_string()).collect(), Some(cur))
}

pub(crate) fn hide_style_text() -> String {
    hide_style_labels()[st::glass_cfg().hide_style.min(2) as usize].to_string()
}

pub(crate) fn choose_hide_style(i: usize) -> bool {
    let mut cfg = st::glass_cfg();
    cfg.hide_style = i.min(2) as u8;
    match st::save_glass(&cfg) {
        Ok(()) => {
            st::broadcast();
            true
        }
        Err(e) => {
            note(e.to_string());
            false
        }
    }
}

/// `oxid-settings.exe` next to this program or in the installed topbar folder.
pub(crate) fn oxid_settings_exe() -> Option<PathBuf> {
    if let Ok(exe) = std::env::current_exe() {
        let sibling = exe.with_file_name("oxid-settings.exe");
        if sibling.is_file() {
            return Some(sibling);
        }
    }
    let installed = PathBuf::from(winrust_common::launch::program_files_dir()).join(r"WinRust\topbar\oxid-settings.exe");
    installed.is_file().then_some(installed)
}

/// The Oxid section: a row that opens oxid-settings.exe, and under the Oxid style its "When hidden" choice.
pub(crate) fn rows() -> Vec<Row> {
    let exe = oxid_settings_exe();
    let mac = st::style() == st::Style::Mac;
    if exe.is_none() && !mac {
        return vec![];
    }
    let mut out = vec![Row::Header("Oxid".into())];
    if exe.is_some() {
        out.push(Row::Item(
            t!("Настройки Oxid…", "Oxid settings…", ar: "إعدادات Oxid…", ja: "Oxid の設定…", pt: "Configurações do Oxid…", zh: "Oxid 设置…", cs: "Nastavení Oxid…", es: "Configuración de Oxid…", de: "Oxid-Einstellungen…", fr: "Paramètres d’Oxid…", tr: "Oxid ayarları…", tw: "Oxid 設定…", ko: "Oxid 설정…", uk: "Налаштування Oxid…", pl: "Ustawienia Oxid…").into(),
            t!("Настроить внешний вид и док", "Appearance and dock", ar: "المظهر والرصيف", ja: "外観とドック", pt: "Aparência e dock", zh: "外观与停靠栏", cs: "Vzhled a dok", es: "Aspecto y muelle", de: "Aussehen und Dock", fr: "Apparence et dock", tr: "Görünüm ve dock", tw: "外觀與停靠欄", ko: "모양 및 독", uk: "Вигляд і док", pl: "Wygląd i dok").into(),
            Cmd::OpenOxidSettings,
        ));
    }
    if mac {
        out.push(Row::Cycle(hidden_label().into(), hide_style_text, Op::OxidHideStyle));
    }
    out
}
