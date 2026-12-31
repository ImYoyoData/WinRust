//! Command execution (`run_cmd`) and UI font picker helpers.

use super::*;

/// Arms `key` for a second click (or confirms it); another key replaces the armed one.
fn arm(armed: &mut Option<String>, key: &str) -> bool {
    let again = armed.as_deref() == Some(key);
    *armed = if again { None } else { Some(key.to_string()) };
    again
}

pub(crate) fn once_more(label: &str) -> bool {
    APP.with_borrow_mut(|a| arm(&mut a.armed, label))
}

/// Transfers a Unicode text block to the clipboard only after preparing it successfully.
fn copy_text(hwnd: HWND, text: &str) -> bool {
    use windows_sys::Win32::{Foundation::GlobalFree, System::{DataExchange::*, Memory::*}};
    const CF_UNICODETEXT: u32 = 13;
    let text = wide(text);
    unsafe {
        let block = GlobalAlloc(GMEM_MOVEABLE, text.len() * std::mem::size_of::<u16>());
        if block.is_null() { return false; }
        let dest = GlobalLock(block);
        if dest.is_null() {
            GlobalFree(block);
            return false;
        }
        std::ptr::copy_nonoverlapping(text.as_ptr(), dest.cast::<u16>(), text.len());
        GlobalUnlock(block);
        if OpenClipboard(hwnd) == 0 {
            GlobalFree(block);
            return false;
        }
        let copied = EmptyClipboard() != 0 && !SetClipboardData(CF_UNICODETEXT, block).is_null();
        CloseClipboard();
        if !copied { GlobalFree(block); } // otherwise the clipboard owns it
        copied
    }
}

/// What a click on an `Item` row does.
pub(crate) unsafe fn run_cmd(hwnd: HWND, label: &str, cmd: Cmd) {
    unsafe {
        let say = |m: String| {
            APP.with_borrow_mut(|a| a.msg = Some(m));
            SetTimer(hwnd, MSG_TIMER, MSG_MS, None);
        };
        match cmd {
            // destructive ones need a second click on the same row
            Cmd::Uninstall(c, _) => {
                if once_more(label) {
                    say(if ext::uninstall(&c) { trf!("rust_settings.uninstalling", label) } else { trf!("rust_settings.could_not_start_uninstalling", label) });
                }
            }
            // many drivers at once
            Cmd::Install(wu::Which::All) => {
                if once_more(label) {
                    wu::install(wu::Which::All, ping);
                    ping();
                }
            }
            Cmd::Restore(path) => {
                if once_more(label) {
                    security::restore(path);
                }
            }
            Cmd::RemoveExclusion(path) => {
                if once_more(label) {
                    security::remove_exclusion(path);
                }
            }
            Cmd::RemoveVideo(path) => {
                if once_more(&path) {
                    match live::remove(std::path::Path::new(&path)) {
                        Ok(()) => {
                            let p = pages(); // outside the borrow, as in refresh_page
                            APP.with_borrow_mut(|a| a.pages = p);
                            say(tr!("rust_settings.video_removed").into());
                        }
                        Err(e) => say(e),
                    }
                }
            }
            // never removes: a second click used to unpair the headset someone was trying to connect (#768)
            Cmd::BtDevice(id) => {
                APP.with_borrow_mut(|a| a.armed = None);
                let on = bt::connected(&id);
                bt::connect(id, label.to_string(), !on, ping);
            }
            Cmd::BtRemove(id) => {
                if once_more(&id) {
                    bt::unpair(id, ping);
                }
            }
            c => {
                if !matches!(c, Cmd::BarAction(6)) { // the reset asks twice as well
                    APP.with_borrow_mut(|a| a.armed = None);
                }
                match c {
                    Cmd::Vpn(v) => {
                        let name = v.name.clone();
                        if v.on {
                            std::thread::spawn(move || {
                                ext::hang_up(&name);
                                note(trf!("rust_settings.vpn_disconnected", name));
                            });
                        } else {
                            say(trf!("rust_settings.connecting_to", name));
                            std::thread::spawn(move || note(ext::dial(&name, v.pbk.as_deref()).map_or_else(|e| e, |_| trf!("rust_settings.vpn_connected", name))));
                        }
                    }
                    Cmd::CleanTemp => {
                        ext::clean_temp(hwnd, || say(tr!("rust_settings.cleaning").into()), note);
                    }
                    Cmd::ResetColors => {
            look::reset_colors();
            InvalidateRect(hwnd, null(), 0);
        }
        Cmd::OpenPage(p) => {
            goto(hwnd, p);
            return;
        }
        Cmd::BarAction(id) => {
            if id == 6 && !once_more(label) { return; }
            if id == 1 {
                topbar_opts::cards::open_bar_menu();
                APP.with_borrow_mut(|a| { (a.scroll, a.hover, a.armed) = (0, None, None); });
                refresh_page(hwnd);
                return;
            }
            if let Some(m) = topbar_opts::editors::run_action(hwnd, id) { say(m); }
            if matches!(id, 0 | 5 | 6 | 10..=25 | 30..=45) { refresh_page(hwnd); }
        }
        Cmd::UiFont => {
            let cur = winrust_common::style::ui_face();
            if let Some(name) = pick_ui_font(hwnd, cur) {
                match winrust_common::style::set_custom_ui_font(&name) {
                    Ok(()) => {
                        sync_ui_font_row(hwnd);
                        say(trf!("rust_settings.ui_font_changed", name));
                    }
                    Err(e) => say(e),
                }
            }
        }
        Cmd::ResetUiFont => {
            match winrust_common::style::set_custom_ui_font("") {
                Ok(()) => {
                    sync_ui_font_row(hwnd);
                    say(tr!("rust_settings.ui_font_reset_to_default").into());
                }
                Err(e) => say(e),
            }
        }
        Cmd::Wallpaper => {
                        match backdrop::choose(hwnd) {
                            Ok(true) => say(tr!("rust_settings.wallpaper_changed").into()),
                            Ok(false) => {}
                            Err(e) => say(e),
                        }
                    }
                    Cmd::LockWallpaper => wall::lock::choose(hwnd),
                    Cmd::LockFromDesktop => wall::lock::set_from_desktop(),
                    Cmd::WallpaperSite(url) => wall::link::open_site(url),
                    Cmd::Video(v) => {
                        if let Err(e) = live::play(Some(&v.path)) {
                            say(e);
                        }
                    }
                    Cmd::AddVideo => {
                        if let Some(file) = sys::pick_file(hwnd, &live::filter()) {
                            match live::add(std::path::Path::new(&file)) {
                                Ok(()) => {
                                    let p = pages(); // the list has a new row
                                    APP.with_borrow_mut(|a| a.pages = p);
                                    refresh_page(hwnd);
                                }
                                Err(e) => say(e),
                            }
                        }
                    }
                    Cmd::Engine => live::open_engine(),
                    Cmd::MoreWalls => {
                        live::toggle_all();
                        APP.with_borrow_mut(|a| a.pages = pages());
                        refresh_page(hwnd);
                    }
                    Cmd::LiveOff => {
                        if let Err(e) = live::play(None) {
                            say(e);
                        }
                    }
                    Cmd::Defender(args) => security::defender(args.iter().map(|a| a.to_string()).collect()),
                    Cmd::ScanFolder => {
                        if let Some(folder) = sys::pick_folder(hwnd) {
                            security::defender(["-Scan", "-ScanType", "3", "-File"].iter().map(|a| a.to_string()).chain([folder]).collect());
                        }
                    }
                    Cmd::DefenderUri(uri) => security::open_uri(hwnd, uri),
                    Cmd::ThemesPage => deskicon_rows::open_theme_page(hwnd),
                    Cmd::SecToggle(kind) => security::toggle_defender(hwnd, kind),
                    Cmd::AddExclusion => {
                        if let Some(folder) = sys::pick_folder(hwnd) {
                            security::add_exclusion(folder);
                        }
                    }
                    Cmd::DefaultApps(app, _) => default_apps::open(hwnd, &app),
                    Cmd::OpenShortcuts(tool) => {
                        if !winrust_common::shortcuts::open_tool(tool) {
                            if winrust_common::shortcuts::open_file_in_notepad() {
                                say(tr!("rust_settings.rust_shortcuts_is_not_installed_opened_s").into());
                            } else {
                                say(tr!("rust_settings.install_rust_shortcuts_from_the_winrust").into());
                            }
                        }
                    }
                    Cmd::EmptyBin => {
                        if ext::empty_bin(hwnd) {
                            say(tr!("rust_settings.recycle_bin_emptied").into());
                        }
                    }
                    Cmd::BtPair(id) => bt::pair(id, ping),
                    Cmd::BtScan => find_bluetooth(),
                    Cmd::BtStop => bt::stop(),
                    Cmd::BtFiles(arg) => {
                        if std::process::Command::new("fsquirt.exe").arg(arg).spawn().is_err() {
                            say(tr!("rust_settings.the_bluetooth_file_transfer_wizard_fsqui").into());
                        }
                    }
                    Cmd::WinRustUpdate => check_winrust_for_channel(),
                    Cmd::WinRustApply(ver) => run_winrust_apply(ver.clone()),
                    Cmd::WinRustRestart(id) => run_winrust_restart(Some(id)),
                    Cmd::WinRustRestartAll => run_winrust_restart(None),
                    Cmd::WinRustDevRetry => retry_dev_plugin_refresh(),
                    Cmd::WinRustDevDownload => download_dev_build(hwnd),
                    Cmd::WinRustDevOpenUrl(url) => open_dev_url(&url),
                    Cmd::WinRustDevOpenFolder(dir) => open_dev_folder(&dir),
                    Cmd::WinRustDevInstallSigned(sha, rid) => install_signed_dev(sha, rid),
                    Cmd::WinRustDevInstallUnsigned => install_unsigned_dev(hwnd),
                    Cmd::WinRustDevReturnStable => toggle_dev_channel(hwnd),
                    Cmd::OpenOxidSettings => match look::oxid::oxid_settings_exe() {
                        Some(exe) => {
                            if !winrust_common::launch::executable_args(&exe, &[]) {
                                say(t!("Не удалось открыть настройки Oxid", "Could not open Oxid settings", ar: "تعذر فتح إعدادات Oxid", ja: "Oxid の設定を開けませんでした", pt: "Não foi possível abrir as configurações do Oxid", zh: "无法打开 Oxid 设置", cs: "Nepodařilo se otevřít nastavení Oxid", es: "No se pudo abrir la configuración de Oxid", de: "Oxid-Einstellungen konnten nicht geöffnet werden", fr: "Impossible d’ouvrir les paramètres d’Oxid", tr: "Oxid ayarları açılamadı", tw: "無法開啟 Oxid 設定", ko: "Oxid 설정을 열 수 없습니다", uk: "Не вдалося відкрити налаштування Oxid", pl: "Nie można otworzyć ustawień Oxid").into());
                            }
                        }
                        None => say(t!("oxid-settings.exe не установлен", "oxid-settings.exe is not installed", ar: "oxid-settings.exe غير مثبت", ja: "oxid-settings.exe がインストールされていません", pt: "oxid-settings.exe não está instalado", zh: "未安装 oxid-settings.exe", cs: "oxid-settings.exe není nainstalován", es: "oxid-settings.exe no está instalado", de: "oxid-settings.exe ist nicht installiert", fr: "oxid-settings.exe n’est pas installé", tr: "oxid-settings.exe yüklü değil", tw: "未安裝 oxid-settings.exe", ko: "oxid-settings.exe가 설치되어 있지 않습니다", uk: "oxid-settings.exe не встановлено", pl: "oxid-settings.exe nie jest zainstalowany").into()),
                    },
                    Cmd::OpenUrl(url) => {
                        if !winrust_common::launch::url(&url) {
                            say(t!("Не удалось открыть ссылку в браузере", "Could not open the link in the browser", ar: "تعذر فتح الرابط في المتصفح", ja: "ブラウザーでリンクを開けませんでした", pt: "Não foi possível abrir o link no navegador", zh: "无法在浏览器中打开链接", cs: "Odkaz se nepodařilo otevřít v prohlížeči", es: "No se pudo abrir el enlace en el navegador", de: "Der Link konnte nicht im Browser geöffnet werden", fr: "Impossible d’ouvrir le lien dans le navigateur", tr: "Bağlantı tarayıcıda açılamadı", tw: "無法在瀏覽器中開啟連結", ko: "브라우저에서 링크를 열 수 없습니다", uk: "Не вдалося відкрити посилання у браузері", pl: "Nie można otworzyć linku w przeglądarce").into());
                        }
                    }
                    Cmd::RestartComputer => {
                        use windows_sys::Win32::UI::WindowsAndMessaging::{MB_ICONQUESTION, MB_OKCANCEL, MessageBoxW};
                        let text = t!("Перезагрузить компьютер сейчас?", "Restart the computer now?", ar: "إعادة تشغيل الكمبيوتر الآن؟", ja: "今すぐコンピューターを再起動しますか？", pt: "Reiniciar o computador agora?", zh: "立即重启电脑吗？", cs: "Restartovat počítač nyní?", es: "¿Reiniciar el equipo ahora?", de: "Den Computer jetzt neu starten?", fr: "Redémarrer l’ordinateur maintenant ?", tr: "Bilgisayar şimdi yeniden başlatılsın mı?", tw: "立即重新啟動電腦嗎？", ko: "지금 컴퓨터를 다시 시작할까요?", uk: "Перезавантажити комп’ютер зараз?", pl: "Zrestartować komputer teraz?");
                        let answer = MessageBoxW(hwnd, wide(text).as_ptr(), wide("WinRust").as_ptr(), MB_OKCANCEL | MB_ICONQUESTION);
                        if answer == 1 {
                            if let Err(e) = winrust_common::power::Action::Restart.run() {
                                say(e.to_string());
                            }
                        }
                    }
                    Cmd::Check => {
                        wu::check(ping);
                        ping();
                    }
                    Cmd::AppsSort => {
                        if let Ok(mut order) = APP_ORDER.lock() { *order = order.next(); }
                        ping();
                    }
                    Cmd::Install(which) => {
                        wu::install(which, ping);
                        ping();
                    }
                    Cmd::Reveal(path) => {
                        if !winrust_common::launch::explorer_select(&path) {
                            say(tr!("rust_settings.could_not_open_file_explorer").into());
                        }
                    }
                    Cmd::PickUpdate(id) => wu::pick(&id),
                    Cmd::PickAllUpdates => wu::pick_all(),
                    Cmd::DisconnectWifi(n) => {
                        winrust_common::portal::clear();
                        if wifi::disconnect(&n.iface) {
                            say(trf!("rust_settings.disconnected_from", n.ssid));
                        } else {
                            say(trf!("rust_settings.could_not_disconnect_from", n.ssid));
                        }
                    }
                    Cmd::Portal => {
                        if !winrust_common::portal::open_current() {
                            say(tr!("rust_settings.could_not_open_the_login_page").into());
                        }
                    }
                    Cmd::ControlApplet(applet) => {
                        if !winrust_common::launch::program(applet) {
                            say(trf!("rust_settings.could_not_open", applet));
                        }
                    }
                    Cmd::NativeSettings(uri) => winrust_common::settings::open_native(uri),
                    Cmd::CopyHardwareInfo(text) => {
                        say(if copy_text(hwnd, &text) {
                            tr!("rust_settings.processor_and_memory_copied")
                        } else {
                            tr!("rust_settings.could_not_copy_processor_and_memory")
                        }.into());
                    }
                    Cmd::CopyWindowsInfo(text) => {
                        say(if copy_text(hwnd, &text) {
                            tr!("rust_settings.windows_details_copied")
                        } else {
                            tr!("rust_settings.could_not_copy_windows_details")
                        }.into());
                    }
                    Cmd::AdapterStatus(guid, up) => {
                        if !net::status::open(hwnd, &guid, up) {
                            say(tr!("rust_settings.could_not_open_adapter_status").into());
                        }
                    }
                    Cmd::Uninstall(..) | Cmd::BtDevice(_) | Cmd::BtRemove(_) | Cmd::Restore(_) | Cmd::RemoveExclusion(_) | Cmd::RemoveVideo(_) => {}
                }
            }
        }
        refresh_page(hwnd);
    }
}

/// Updates cached fonts and the `UI font…` row label without rebuilding all pages.
pub(crate) unsafe fn sync_ui_font_row(hwnd: HWND) {
    refresh_fonts();
    let face = winrust_common::style::ui_face().to_string();
    APP.with_borrow_mut(|a| {
        for p in &mut a.pages {
            for r in &mut p.rows {
                if let Row::Item(_, val, Cmd::UiFont) = r {
                    *val = face.clone();
                }
            }
        }
    });
    unsafe { InvalidateRect(hwnd, null(), 0) };
}

/// Opens Windows' native font picker pre-seeded with `current` and returns the selected family name.
unsafe fn pick_ui_font(hwnd: HWND, current: &str) -> Option<String> {
    use windows_sys::Win32::{
        Graphics::Gdi::LOGFONTW,
        UI::Controls::Dialogs::{CF_INITTOLOGFONTSTRUCT, CF_SCREENFONTS, CHOOSEFONTW, ChooseFontW},
    };
    unsafe {
        let mut lf: LOGFONTW = std::mem::zeroed();
        lf.lfHeight = -16;
        lf.lfWeight = 400;
        for (dst, src) in lf.lfFaceName.iter_mut().zip(current.encode_utf16()) {
            *dst = src;
        }
        let mut cf: CHOOSEFONTW = std::mem::zeroed();
        cf.lStructSize = std::mem::size_of::<CHOOSEFONTW>() as u32;
        cf.hwndOwner = hwnd;
        cf.lpLogFont = &mut lf;
        cf.Flags = CF_SCREENFONTS | CF_INITTOLOGFONTSTRUCT;
        if ChooseFontW(&mut cf) == 0 {
            return None;
        }
        let end = lf.lfFaceName.iter().position(|&c| c == 0).unwrap_or(lf.lfFaceName.len());
        let name = String::from_utf16_lossy(&lf.lfFaceName[..end]).trim().to_string();
        (!name.is_empty()).then_some(name)
    }
}

#[cfg(test)]
mod tests {
    use super::arm;

    #[test]
    fn a_second_click_confirms_only_the_same_key() {
        let mut armed = None;
        assert!(!arm(&mut armed, "a.mp4"));
        assert_eq!(armed.as_deref(), Some("a.mp4"));
        assert!(!arm(&mut armed, "b.mp4"), "another row disarms the first and arms itself");
        assert_eq!(armed.as_deref(), Some("b.mp4"));
        assert!(arm(&mut armed, "b.mp4"), "the same row confirms");
        assert_eq!(armed, None);
        assert!(!arm(&mut armed, "b.mp4"), "it starts over");
    }
}

