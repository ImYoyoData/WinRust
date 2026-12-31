use super::*;

// ---------- menus ----------

pub(crate) const M_SHEET: usize = 1; // new sheet
pub(crate) const M_DELSHEET: usize = 2;
pub(crate) const M_MAP: usize = 3;
pub(crate) const M_UNMAP: usize = 4;
pub(crate) const M_ICONS: usize = 5;
pub(crate) const M_LIST: usize = 6;
pub(crate) const M_DELETE: usize = 11;
pub(crate) const M_RENAME: usize = 22;
pub(crate) const M_LOCK: usize = 23;
pub(crate) const M_COLLAPSE: usize = 24;
pub(crate) const M_SORT_NAME: usize = 30;
pub(crate) const M_SORT_DATE: usize = 31;
pub(crate) const M_SORT_SIZE: usize = 32;
/// Extra fence menu commands (organized, rules, tabs, border, glass).
pub(crate) const M_ORGANIZE: usize = 60;
pub(crate) const M_RENAME_FENCE: usize = 61;
pub(crate) const M_BORDER: usize = 62;
pub(crate) const M_HOVER_SWITCH: usize = 63;
pub(crate) const M_OUTLINE: usize = 68;
pub(crate) const M_TAB_BASE: usize = 64; // 64..=67: Top, Bottom, Left, Right
pub(crate) const M_RULE_DOCS: usize = 70;
pub(crate) const M_RULE_MEDIA: usize = 71;
pub(crate) const M_RULE_OTHER: usize = 72;
pub(crate) const M_RULE_CUSTOM: usize = 73;
pub(crate) const M_RULE_CLEAR: usize = 74;
pub(crate) const M_RULE_DIRS: usize = 75;
pub(crate) const M_ADD_DOCS: usize = 80;
pub(crate) const M_ADD_MEDIA: usize = 81;
pub(crate) const M_ADD_OTHER: usize = 82;
pub(crate) const M_ADD_CUSTOM: usize = 83;
pub(crate) const M_GLASS_BASE: usize = 90; // 90 Auto, 91 On, 92 Off
/// Top entry added to the Shell's own file menu for members of a WinRust item sheet (not a mirrored folder).
pub(crate) const SHELL_RELEASE_ID: u32 = 0x901C;

/// The icon size menu ids in desktop preset order (7..=10).
pub(crate) const SIZES: [(usize, u32); 4] = [(7, 75), (8, 85), (9, 100), (10, 125)];

/// The filesystem paths of the selected fence items, in display order, and whether this is an items sheet whose
/// membership can be released. A folder mirror returns real files under that folder; a pane/namespace row returns none.
pub(crate) fn selected_item_paths(i: usize, selected: &[usize]) -> (Vec<PathBuf>, bool) {
    FENCES.lock().ok().and_then(|f| {
        let f = f.get(i)?;
        let s = f.sheets.get(f.active)?;
        let paths = selected.iter().filter_map(|&k| s.items.get(k).map(|name| item_path(s, name))).collect();
        Some((paths, s.dir().is_none()))
    }).unwrap_or((vec![], false))
}

/// Right-click on one or more fence items opens the real Shell context menu for those exact filesystem paths, so the
/// registered verbs of each file type (7-Zip, Office, Open with, Send to, Properties, …) are available. Multiple
/// selected items are passed together, as Explorer does. The owner desktop window hosts the menu and post-menu
/// work, exactly like the desktop's own item menu. Ordinary item sheets also get one WinRust entry on top to release
/// the selected icons back to the desktop; mirrored files stay in their folder and have no such entry.
pub(crate) unsafe fn item_menu(h: HWND, i: usize, k: usize, at: POINT) {
    unsafe {
    // Right-clicking a member of a multi-selection keeps it, so every command acts on the whole selection.
    let selected = {
        let chosen = selection_indices(i);
        if chosen.is_empty() { vec![k] } else { chosen }
    };
    let (paths, items_sheet) = selected_item_paths(i, &selected);
    if paths.is_empty() { return; }
    let owner = GetWindow(h, GW_OWNER);
    let shell_host = if owner.is_null() { h } else { owner };
    let mut extra: Vec<(u32, &str)> = vec![];
    if can_shortcut_to_desktop(&paths) {
        extra.push((MENU_SHORTCUT_DESKTOP, send_to_desktop_label()));
    }
    if items_sheet {
        extra.push((SHELL_RELEASE_ID, t!("Вернуть на рабочий стол", "Move back to the desktop", ja: "デスクトップへ戻す", pt: "Devolver à área de trabalho", zh: "移出到桌面", es: "Devolver al escritorio", de: "Zurück auf den Desktop", fr: "Renvoyer au bureau", tr: "Masaüstüne geri koy", tw: "移出到桌面", ko: "바탕 화면으로 꺼내기", pl: "Przenieś z powrotem na pulpit")));
    }
    // `undoable = false`: these are real desktop / mirrored-folder files, so the Shell invokes its own verbs directly.
    // A mirrored folder refreshes on the next tick; item-sheet membership is reconciled against the filesystem too.
    match sh::show(shell_host, &paths, &extra, Some(at), false) {
        Ok(sh::MenuChoice::Custom(id)) => {
            if id == SHELL_RELEASE_ID { release_items(h, i, &selected); }
            else if id == crate::MENU_OPEN_WITH && paths.len() == 1 { crate::openwith::open_with(shell_host, &paths[0]); }
            else if id == crate::MENU_SHORTCUT_DESKTOP { crate::shortcuts_on_desktop(shell_host, &paths); }
        }
        Ok(sh::MenuChoice::EmptyBin) => crate::recycle::empty_from_menu(shell_host),
        _ => {}
    }
    }
}

/// The fence flags the background menu needs, read once while the lock is held.
struct FenceMenuState {
    sheets: usize,
    is_mirror: bool,
    locked: bool,
    collapsed: bool,
    own_opacity: Option<u8>,
    tab_pos: TabPos,
    border: bool,
    glass: GlassMode,
    active_rule: Option<Rule>,
    hover_switch: bool,
    outline: bool,
}

impl FenceMenuState {
    fn read(i: usize) -> Self {
        FENCES.lock().ok().and_then(|f| f.get(i).map(|f| {
            let sh = f.sheets.get(f.active);
            FenceMenuState {
                sheets: f.sheets.len(), is_mirror: sh.is_some_and(|s| s.dir().is_some()), locked: f.locked, collapsed: f.collapsed,
                own_opacity: f.opacity, tab_pos: f.tab_pos, border: f.border, glass: f.glass,
                active_rule: sh.and_then(|s| s.rule.clone()), hover_switch: f.hover_switch, outline: f.outline,
            }
        })).unwrap_or(FenceMenuState {
            sheets: 0, is_mirror: false, locked: false, collapsed: false, own_opacity: None, tab_pos: TabPos::Top,
            border: true, glass: GlassMode::Auto, active_rule: None, hover_switch: true, outline: true,
        })
    }
}

pub(crate) unsafe fn bg_menu(h: HWND, i: usize, at: POINT) {
    unsafe {
    clear_selections(); // any click on the fence's chrome/background cancels item highlights
    let m = CreatePopupMenu();
    let FenceMenuState { sheets, is_mirror, locked, collapsed, own_opacity, tab_pos, border, glass, active_rule, hover_switch, outline } = FenceMenuState::read(i);
    menu::item(m, M_SHEET, "\u{E710}", t!("Создать вкладку", "New sheet", ja: "シートを新規作成", pt: "Nova folha", zh: "新建 sheet", es: "Nueva hoja", de: "Neues Blatt", fr: "Nouvelle feuille", tr: "Yeni sayfa", tw: "新增頁面", ko: "새 시트", pl: "Nowy arkusz"), false);
    menu::item(m, M_RENAME, "\u{E8AC}", t!("Переименовать вкладку…", "Rename this sheet…", ja: "このシートの名前を変更…", pt: "Renomear esta folha…", zh: "重命名这个 sheet…", es: "Renombrar esta hoja…", de: "Dieses Blatt umbenennen …", fr: "Renommer cette feuille…", tr: "Bu sayfayı yeniden adlandır…", tw: "重新命名此頁面…", ko: "이 시트 이름 바꾸기…", pl: "Zmień nazwę tego arkusza…"), false);
    // The last sheet cannot be deleted on its own: with one sheet the only way out is dissolving the whole fence.
    if sheets > 1 { menu::item(m, M_DELSHEET, "\u{E74D}", t!("Удалить вкладку", "Delete this sheet", ja: "このシートを削除", pt: "Excluir esta folha", zh: "删除这个 sheet", es: "Eliminar esta hoja", de: "Dieses Blatt löschen", fr: "Supprimer cette feuille", tr: "Bu sayfayı sil", tw: "刪除此頁面", ko: "이 시트 삭제", pl: "Usuń ten arkusz"), false); }
    menu::sep(m);
    menu::item(m, M_MAP, "\u{E8B7}", t!("Отображать содержимое папки…", "Mirror a folder…", ja: "フォルダーを割り当て…", pt: "Espelhar pasta…", zh: "映射文件夹…", es: "Reflejar carpeta…", de: "Ordner spiegeln …", fr: "Refléter un dossier…", tr: "Klasör eşle…", tw: "映射資料夾…", ko: "폴더 미러…", pl: "Odzwierciedl folder…"), false);
    // Only a mapped folder can be restored. On an ordinary storage sheet this command would wipe its membership.
    if is_mirror { menu::item(m, M_UNMAP, "\u{E892}", t!("Вернуться к обычной вкладке", "Back to an items sheet", ja: "収納に戻す", pt: "Voltar a cerca", zh: "恢复为收纳格", es: "Volver a cerca", de: "Zurück zum Elementblatt", fr: "Revenir à la fence", tr: "Çite dön", tw: "恢復為收納格", ko: "펜스로 돌아가기", pl: "Wróć do arkusza z elementami"), false); }
    menu::sep(m);
    menu::item(m, M_ICONS, "\u{E8A9}", t!("Значки", "Icons", ja: "アイコン", pt: "Ícones", zh: "图标视图", es: "Iconos", de: "Symbole", fr: "Icônes", tr: "Simgeler", tw: "圖示檢視", ko: "아이콘 보기", pl: "Ikony"), FENCES.lock().map(|f| f.get(i).is_some_and(|f| f.sheets.get(f.active).is_some_and(|s| s.view == View::Icons))).unwrap_or(false));
    menu::item(m, M_LIST, "\u{EA37}", t!("Список", "List", ja: "リスト", pt: "Lista", zh: "列表视图", es: "Lista", de: "Liste", fr: "Liste", tr: "Liste", tw: "清單檢視", ko: "목록 보기", pl: "Lista"), FENCES.lock().map(|f| f.get(i).is_some_and(|f| f.sheets.get(f.active).is_some_and(|s| s.view == View::List))).unwrap_or(false));
    // the icon size: the desktop's own presets, so a fence matches the desktop's icons step for step
    let sizes = CreatePopupMenu();
    let cur_scale = FENCES.lock().ok().and_then(|f| f.get(i).and_then(|f| f.sheets.get(f.active)).map(|s| s.scale)).unwrap_or(100);
    for (id, preset) in SIZES {
        let label = match preset {
            75 => t!("Мелкие значки", "Small icons", ja: "小アイコン", pt: "Ícones pequenos", zh: "小图标", es: "Iconos pequeños", de: "Kleine Symbole", fr: "Petites icônes", tr: "Küçük simgeler", tw: "小圖示", ko: "작은 아이콘", pl: "Małe ikony"),
            85 => t!("Компактный вид", "Compact", ja: "コンパクト", pt: "Compacto", zh: "紧凑", es: "Compacto", de: "Kompakt", fr: "Compact", tr: "Kompakt", tw: "緊密", ko: "컴팩트", pl: "Kompaktowy"),
            125 => t!("Крупные значки", "Large icons", ja: "大きいアイコン", pt: "Ícones grandes", zh: "大图标", es: "Iconos grandes", de: "Große Symbole", fr: "Grandes icônes", tr: "Büyük simgeler", tw: "大圖示", ko: "큰 아이콘", pl: "Duże ikony"),
            _ => t!("Обычные значки", "Medium icons", ja: "中アイコン", pt: "Ícones médios", zh: "中图标", es: "Iconos medianos", de: "Mittlere Symbole", fr: "Icônes moyennes", tr: "Orta simgeler", tw: "中圖示", ko: "중간 아이콘", pl: "Średnie ikony"),
        };
        menu::item(sizes, id, "\u{E740}", label, preset == cur_scale);
    }
    menu::submenu(m, "\u{E740}", t!("Размер значков", "Icon size", ja: "アイコンのサイズ", pt: "Tamanho dos ícones", zh: "图标大小", es: "Tamaño de los iconos", de: "Symbolgröße", fr: "Taille des icônes", tr: "Simge boyutu", tw: "圖示大小", ko: "아이콘 크기", pl: "Rozmiar ikon"), sizes);
    // The desktop background menu's own three arrange commands, applied to this sheet's item order.
    let sort = CreatePopupMenu();
    menu::item(sort, M_SORT_NAME, "\u{E8D2}", t!("Упорядочить значки по имени", "Sort icons by name", ja: "名前順にアイコンを並べ替え", pt: "Classificar ícones por nome", zh: "按名称排列图标", es: "Ordenar íconos por nombre", de: "Symbole nach Name sortieren", fr: "Trier les icônes par nom", tr: "Simgeleri ada göre sırala", tw: "依名稱排列圖示", pl: "Sortuj ikony według nazwy"), false);
    menu::item(sort, M_SORT_DATE, "\u{E787}", t!("Упорядочить значки по дате", "Sort icons by date", ja: "日付順にアイコンを並べ替え", pt: "Classificar ícones por data", zh: "按日期排列图标", es: "Ordenar íconos por fecha", de: "Symbole nach Datum sortieren", fr: "Trier les icônes par date", tr: "Simgeleri tarihe göre sırala", tw: "依日期排列圖示", pl: "Sortuj ikony według daty"), false);
    menu::item(sort, M_SORT_SIZE, "\u{E9D9}", t!("Упорядочить значки по размеру", "Sort icons by size", ja: "サイズ順にアイコンを並べ替え", pt: "Classificar ícones por tamanho", zh: "按大小排列图标", es: "Ordenar íconos por tamaño", de: "Symbole nach Größe sortieren", fr: "Trier les icônes par taille", tr: "Simgeleri boyuta göre sırala", tw: "依大小排列圖示", pl: "Sortuj ikony według rozmiaru"), false);
    menu::submenu(m, "\u{E8CB}", t!("Сортировка", "Sort by", ja: "並べ替え", pt: "Classificar por", zh: "排序方式", es: "Ordenar por", de: "Sortieren nach", fr: "Trier par", tr: "Sırala", tw: "排序方式", pl: "Sortuj według"), sort);
    // One-click organize: sort desktop files into boxes with rules (presets are created if none exist).
    menu::item(m, M_ORGANIZE, "\u{E9D5}", t!("Упорядочить сейчас", "Organize now", ar: "ترتيب الآن", ja: "今すぐ整理", pt: "Organizar agora", zh: "一键整理", es: "Organizar ahora", de: "Jetzt organisieren", fr: "Organiser maintenant", tr: "Şimdi düzenle", tw: "一鍵整理", uk: "Упорядкувати зараз", pl: "Uporządkuj teraz"), false);
    // Rule of the active sheet + adding new rule boxes.
    let rule_menu = CreatePopupMenu();
    menu::item(rule_menu, M_RULE_DOCS, "", t!("Документы", "Documents", ja: "ドキュメント", pt: "Documentos", zh: "文档", es: "Documentos", de: "Dokumente", fr: "Documents", tr: "Belgeler", tw: "文件", ko: "문서", uk: "Документи", pl: "Dokumenty"), active_rule.as_ref().is_some_and(|r| !r.catch_all && r.exts == preset_docs().exts));
    menu::item(rule_menu, M_RULE_MEDIA, "", t!("Изображения и видео", "Images & videos", ja: "画像と動画", pt: "Imagens e vídeos", zh: "图片视频", es: "Imágenes y vídeos", de: "Bilder & Videos", fr: "Images et vidéos", tr: "Resimler ve videolar", tw: "圖片與影片", ko: "이미지 및 동영상", uk: "Зображення та відео", pl: "Obrazy i wideo"), active_rule.as_ref().is_some_and(|r| !r.catch_all && r.exts == preset_media().exts));
    menu::item(rule_menu, M_RULE_OTHER, "", t!("Другое (остальное)", "Others (everything else)", ja: "その他 (残り)", pt: "Outros (todo o resto)", zh: "其它（其余全部）", es: "Otros (todo lo demás)", de: "Sonstiges (alles Übrige)", fr: "Autres (tout le reste)", tr: "Diğer (kalan her şey)", tw: "其他（其餘全部）", ko: "기타(나머지 전부)", uk: "Інше (все інше)", pl: "Inne (wszystko pozostałe)"), active_rule.as_ref().is_some_and(|r| r.catch_all));
    menu::item(rule_menu, M_RULE_CUSTOM, "", t!("Настроить расширения…", "Custom suffixes…", ja: "拡張子を設定…", pt: "Sufixos personalizados…", zh: "配置规则后缀…", es: "Sufijos personalizados…", de: "Eigene Endungen…", fr: "Extensions personnalisées…", tr: "Özel uzantılar…", tw: "設定規則副檔名…", ko: "사용자 지정 확장자…", uk: "Власні розширення…", pl: "Własne rozszerzenia…"), false);
    if active_rule.is_some() {
        menu::sep(rule_menu);
        if let Some(r) = &active_rule {
            menu::item(rule_menu, M_RULE_DIRS, "", t!("Включать папки", "Include folders", ja: "フォルダーも含める", pt: "Incluir pastas", zh: "包含文件夹", es: "Incluir carpetas", de: "Ordner einschließen", fr: "Inclure les dossiers", tr: "Klasörleri dahil et", tw: "包含資料夾", ko: "폴더 포함", uk: "Включати папки", pl: "Uwzględnij foldery"), r.include_dirs);
        }
        menu::item(rule_menu, M_RULE_CLEAR, "", t!("Убрать правило", "Remove rule", ja: "ルールを削除", pt: "Remover regra", zh: "清除规则", es: "Quitar regla", de: "Regel entfernen", fr: "Supprimer la règle", tr: "Kuralı kaldır", tw: "清除規則", ko: "규칙 제거", uk: "Прибрати правило", pl: "Usuń regułę"), false);
    }
    menu::submenu(m, "\u{E8EC}", t!("Правило сортировки", "Organize rule", ja: "整理ルール", pt: "Regra de organização", zh: "整理规则", es: "Regla de organización", de: "Sortierregel", fr: "Règle de tri", tr: "Düzenleme kuralı", tw: "整理規則", ko: "정리 규칙", uk: "Правило сортування", pl: "Reguła sortowania"), rule_menu);
    let add_menu = CreatePopupMenu();
    menu::item(add_menu, M_ADD_DOCS, "", t!("Документы", "Documents", zh: "文档", tw: "文件", ja: "ドキュメント", es: "Documentos", de: "Dokumente", fr: "Documents", pt: "Documentos"), false);
    menu::item(add_menu, M_ADD_MEDIA, "", t!("Изображения и видео", "Images & videos", zh: "图片视频", tw: "圖片與影片", ja: "画像と動画", es: "Imágenes y vídeos", de: "Bilder & Videos", fr: "Images et vidéos", pt: "Imagens e vídeos"), false);
    menu::item(add_menu, M_ADD_OTHER, "", t!("Другое", "Others", zh: "其它", tw: "其他", ja: "その他", es: "Otros", de: "Sonstiges", fr: "Autres", pt: "Outros"), false);
    menu::item(add_menu, M_ADD_CUSTOM, "", t!("Настраиваемый бокс", "Custom box", zh: "自定义规则盒子", tw: "自訂規則盒子", ja: "カスタムボックス", es: "Caja personalizada", de: "Eigene Box", fr: "Boîte personnalisée", pt: "Caixa personalizada"), false);
    menu::submenu(m, "\u{E710}", t!("Добавить бокс с правилом", "Add rule box", zh: "添加规则盒子", tw: "新增規則盒子", ja: "ルールボックスを追加", es: "Añadir caja con regla", de: "Regelbox hinzufügen", fr: "Ajouter une boîte à règle", pt: "Adicionar caixa com regra"), add_menu);
    // Where the sheet tabs sit, whether the border shows, and the glass override.
    let tabs_menu = CreatePopupMenu();
    for (k, pos) in [TabPos::Top, TabPos::Bottom, TabPos::Left, TabPos::Right].into_iter().enumerate() {
        menu::item(tabs_menu, M_TAB_BASE + k, "", pos.label(), tab_pos == pos);
    }
    menu::sep(tabs_menu);
    menu::item(tabs_menu, M_HOVER_SWITCH, "", t!("Переключать вкладку при наведении", "Switch sheet on tab hover", ja: "タブをポイントで切り替え", pt: "Trocar folha ao passar o mouse na aba", zh: "悬停标签自动切换", es: "Cambiar hoja al pasar por la pestaña", de: "Blatt beim Überfahren des Tabs wechseln", fr: "Changer de feuille au survol d’un onglet", tr: "Sekme üzerine gelince sayfayı değiştir", tw: "滑過分頁自動切換", ko: "탭에 마우스를 올리면 시트 전환", pl: "Przełącz arkusz po najechaniu na kartę"), hover_switch);
    menu::submenu(m, "\u{E8A9}", t!("Расположение вкладок", "Tab position", ja: "タブの位置", pt: "Posição das abas", zh: "标签位置", es: "Posición de pestañas", de: "Registerposition", fr: "Position des onglets", tr: "Sekme konumu", tw: "分頁位置", ko: "탭 위치", uk: "Розташування вкладок", pl: "Położenie kart"), tabs_menu);
    menu::item(m, M_BORDER, "", t!("Показывать рамку", "Show border", ja: "枠線を表示", pt: "Mostrar borda", zh: "显示边框", es: "Mostrar borde", de: "Rahmen anzeigen", fr: "Afficher la bordure", tr: "Kenarlığı göster", tw: "顯示外框", ko: "테두리 표시", uk: "Показувати рамку", pl: "Pokaż obramowanie"), border);
    menu::item(m, M_OUTLINE, "", t!("Обводка значков и текста", "Icon and text outlines", ja: "アイコンと文字の縁取り", pt: "Contorno de ícones e texto", zh: "图标和文字描边", es: "Contorno de iconos y texto", de: "Kontur für Symbole und Text", fr: "Contour des icônes et du texte", tr: "Simge ve yazı konturu", tw: "圖示與文字描邊", ko: "아이콘 및 텍스트 외곽선", uk: "Обведення значків і тексту", pl: "Obrys ikon i tekstu"), outline);
    let glass_menu = CreatePopupMenu();
    for (k, mode) in [GlassMode::Auto, GlassMode::On, GlassMode::Off].into_iter().enumerate() {
        menu::item(glass_menu, M_GLASS_BASE + k, "", mode.label(), glass == mode);
    }
    menu::submenu(m, "", t!("Матовое стекло", "Frosted glass", ja: "すりガラス", pt: "Vidro fosco", zh: "毛玻璃效果", es: "Cristal esmerilado", de: "Milchglas", fr: "Verre dépoli", tr: "Buzlu cam", tw: "毛玻璃效果", ko: "반투명 유리", uk: "Матове скло", pl: "Szkło matowe"), glass_menu);
    menu::sep(m);
    menu::item(m, M_COLLAPSE, "\u{E70D}", t!("Сворачивать (разворачивать при наведении)", "Collapse (expand on hover)", ja: "折りたたむ（ホバーで展開）", pt: "Recolher (expandir ao passar o mouse)", zh: "折叠（悬停展开）", es: "Contraer (expandir al pasar)", de: "Einklappen (beim Überfahren aufklappen)", fr: "Réduire (déplier au survol)", tr: "Daralt (üzerine gelince aç)", tw: "收合（滑過展開）", ko: "접기(가져가면 펼침)", pl: "Zwiń (rozwiń po najechaniu)"), collapsed);
    menu::item(m, M_LOCK, "\u{E72E}", t!("Закрепить положение", "Lock position", ja: "位置を固定", pt: "Fixar posição", zh: "锁定位置", es: "Bloquear posición", de: "Position sperren", fr: "Verrouiller la position", tr: "Konumu kilitle", tw: "鎖定位置", ko: "위치 고정", pl: "Zablokuj pozycję"), locked);
    // the background opacity of this fence (its own choice, or the default/bar while None)
    let opacity = CreatePopupMenu();
    for (idx, setting) in std::iter::once(None).chain(FENCE_OPACITY_STEPS.iter().copied().map(Some)).enumerate() {
        let mid = FENCE_OPACITY_BASE_ID + idx;
        let label = match setting {
            None => t!("Как у панели задач", "Follow taskbar", ar: "مثل شريط المهام", ja: "タスクバーに合わせる", pt: "Seguir a barra de tarefas", zh: "跟随任务栏", cs: "Podle panelu úloh", tw: "跟隨工作列", ko: "작업 표시줄 따름", tr: "Görev çubuğunu izle", fr: "Suivre la barre des tâches", de: "Taskleiste folgen", es: "Seguir la barra de tareas", uk: "Як у панелі завдань", pl: "Śledź pasek zadań").to_string(),
            Some(p) => format!("{p} %"),
        };
        menu::item(opacity, mid, "", &label, own_opacity == setting);
    }
    menu::submenu(m, "", t!("Непрозрачность фона", "Background opacity", ar: "عتامة الخلفية", ja: "背景の不透明度", pt: "Opacidade do fundo", zh: "背景不透明度", cs: "Krytí pozadí", tw: "背景不透明度", ko: "배경 불투명도", tr: "Arka plan opaklığı", fr: "Opacité du fond", de: "Deckkraft des Hintergrunds", es: "Opacidad del fondo", uk: "Непрозорість тла", pl: "Krycie tła"), opacity);
    menu::sep(m);
    let dissolve = t!("Расформировать группу", "Dissolve fence", ja: "フェンスを解散", pt: "Dissolver cerca", zh: "解散格子", es: "Disolver valla", de: "Fence auflösen", fr: "Dissoudre la fence", tr: "Çiti dağıt", tw: "解散收納格", ko: "펜스 해산", pl: "Rozwiąż zagrodę");
    menu::item(m, M_DELETE, "\u{E74D}", dissolve, false);
    let id = menu::track_at(h, m, Some(at)) as usize;
    let mut changed = false;
    let mut want_delete = false;
    let mut want_map = false;
    let mut want_rename = false;
    let mut opacity_changed = false;
    let mut collapse_changed = false;
    let mut want_organize = false;
    let mut want_title_edit = false;
    let mut want_rule_edit = false;
    let mut want_add_rule: Option<RuleKind> = None;
    // the lock never spans a dialog: the modal folder box pumps messages, and paint would re-enter the lock
    if let Ok(mut f) = FENCES.lock() {
        if let Some(f) = f.get_mut(i) {
            if let Some(setting) = opacity_choice_for_id(id) {
                if f.opacity != setting { f.opacity = setting; opacity_changed = true; changed = true; }
            } else { match id {
                M_SHEET if f.sheets.len() < MAX_SHEETS => { let n = f.sheets.len() + 1; f.sheets.push(Sheet::new(&default_sheet_title(n))); f.active = f.sheets.len() - 1; f.sel.borrow_mut().clear(); f.scroll.set(0); changed = true; }
                M_DELSHEET if f.sheets.len() > 1 => { f.sheets.remove(f.active); f.active = f.active.saturating_sub(1); f.sel.borrow_mut().clear(); f.scroll.set(0); changed = true; }
                M_MAP => want_map = true,
                M_UNMAP => {
                    let position = f.active + 1;
                    if let Some(s) = f.sheets.get_mut(f.active) {
                        if s.folder.take().is_some() {
                            s.watch = None;
                            s.items.clear();
                            s.title = default_sheet_title(position); // freshly initialized blank storage sheet name
                            f.sel.borrow_mut().clear();
                            f.scroll.set(0);
                            changed = true;
                        }
                    }
                }
                M_ICONS | M_LIST => { if let Some(s) = f.sheets.get_mut(f.active) { s.view = if id == M_ICONS { View::Icons } else { View::List }; changed = true; } }
                M_SORT_NAME | M_SORT_DATE | M_SORT_SIZE => {
                    if let Some(s) = f.sheets.get_mut(f.active) {
                        let col = match id { M_SORT_DATE => 1, M_SORT_SIZE => 3, _ => 0 };
                        if sort_sheet_items(s, col) { f.sel.borrow_mut().clear(); changed = true; }
                    }
                }
                id if SIZES.iter().any(|(sid, _)| *sid == id) => { if let Some((_, preset)) = SIZES.iter().find(|(sid, _)| *sid == id) { if let Some(s) = f.sheets.get_mut(f.active) { s.scale = *preset; changed = true; } } }
                M_LOCK => { f.locked = !f.locked; changed = true; }
                M_COLLAPSE => {
                    f.collapsed = !f.collapsed;
                    let mut a = f.anim.borrow_mut();
                    a.hover_expand = false;
                    a.hover_armed = false;
                    a.last_ms = ui::now();
                    collapse_changed = true;
                    changed = true;
                }
                M_DELETE => want_delete = true,
                M_RENAME => want_rename = true,
                M_RENAME_FENCE => want_title_edit = true,
                M_ORGANIZE => want_organize = true,
                M_BORDER => { f.border = !f.border; changed = true; }
                M_HOVER_SWITCH => { f.hover_switch = !f.hover_switch; changed = true; }
                M_OUTLINE => { f.outline = !f.outline; changed = true; }
                id if (M_GLASS_BASE..M_GLASS_BASE + 3).contains(&id) => {
                    let g = match id - M_GLASS_BASE { 1 => GlassMode::On, 2 => GlassMode::Off, _ => GlassMode::Auto };
                    if f.glass != g { f.glass = g; opacity_changed = true; changed = true; }
                }
                id if (M_TAB_BASE..M_TAB_BASE + 4).contains(&id) => {
                    let pos = match id - M_TAB_BASE { 1 => TabPos::Bottom, 2 => TabPos::Left, 3 => TabPos::Right, _ => TabPos::Top };
                    if f.tab_pos != pos { f.tab_pos = pos; f.tab_scroll.set(0); changed = true; }
                }
                M_RULE_DOCS | M_RULE_MEDIA | M_RULE_OTHER => {
                    if let Some(s) = f.sheets.get_mut(f.active).filter(|s| s.folder.is_none()) {
                        s.rule = Some(match id { M_RULE_MEDIA => preset_media(), M_RULE_OTHER => preset_other(), _ => preset_docs() });
                        changed = true;
                    }
                }
                M_RULE_CUSTOM => want_rule_edit = true,
                M_RULE_CLEAR => {
                    if let Some(s) = f.sheets.get_mut(f.active) { if s.rule.take().is_some() { changed = true; } }
                }
                M_RULE_DIRS => {
                    if let Some(r) = f.sheets.get_mut(f.active).and_then(|s| s.rule.as_mut()) { r.include_dirs = !r.include_dirs; changed = true; }
                }
                M_ADD_DOCS => want_add_rule = Some(RuleKind::Docs),
                M_ADD_MEDIA => want_add_rule = Some(RuleKind::Media),
                M_ADD_OTHER => want_add_rule = Some(RuleKind::Other),
                M_ADD_CUSTOM => want_add_rule = Some(RuleKind::Custom),
                _ => {}
            } }
        }
    }
    if want_map {
        if let Some(folder) = winrust_picker::choose_folder(GetParent(h), None, None) {
            let names = folder_names(&folder).unwrap_or_default();
            let title = folder_sheet_title(&folder);
            trace(&format!("fence{i} map folder {folder:?}: {} entries, title={title:?}", names.len()));
            if let Ok(mut f) = FENCES.lock() {
                if let Some(f) = f.get_mut(i) {
                    if let Some(s) = f.sheets.get_mut(f.active) {
                        s.folder = Some(folder);
                        s.watch = None;
                        s.items = names;
                        if let Some(title) = title { s.title = title; }
                        f.sel.borrow_mut().clear();
                        f.scroll.set(0);
                        changed = true;
                    }
                }
            }
        }
    }
    if want_organize {
        organize_desktop(h, i);
        return;
    }
    if want_title_edit {
        let _ = PostMessageW(h, WM_RENAME_TAB, i, 1);
        return;
    }
    if want_rule_edit {
        let _ = PostMessageW(h, WM_RENAME_TAB, i, 2);
        return;
    }
    if let Some(kind) = want_add_rule {
        add_rule_sheet(h, i, kind);
        if matches!(kind, RuleKind::Custom) {
            let _ = PostMessageW(h, WM_RENAME_TAB, i, 2);
        }
        return;
    }
    if want_rename {
        // the rename box opens after the menu is gone: the menu's own teardown must not race it
        let _ = PostMessageW(h, WM_RENAME_TAB, i, 0);
        return;
    }
    if want_delete { delete(h, i); save(); return; } // delete() re-indexes the rest and tells the desktop
    if opacity_changed { apply_opacity(h, i); }
    if collapse_changed { ensure_timer(h); }
    if changed { fit_min_width(h, i); save(); InvalidateRect(h, ptr::null(), 0); reload_desktop(h); }
    // track_at destroyed the menu already
    }
}