//! Tencent DeskGo (腾讯桌面整理) one-time fence import.
//!
//! `%APPDATA%\Tencent\DeskGo\FencesDataFile.dat` is an RC4-encrypted UTF-8 XML document. The key is the same
//! 38-byte ASCII string DeskGo stores in its `Features64.dll` (DeskGo 3.0.1409.127). Records are separated by
//! `<|>` inside XML CDATA blocks; box fields 19..22 hold the expanded rectangle when they are valid.

use super::*;

const DESKGO_RC4_KEY: &[u8] = b"{8CEFC9E6-A2B4-4c2a-823C-6903A31139FA}";
const SEP: &str = "<|>";
const MAX_ITEMS: usize = 512;
pub(crate) const PROMPT_TIMER: usize = 0x4447;

/// The DeskGo data file in the signed-in user's roaming profile, when it exists.
pub(crate) fn file_path() -> Option<PathBuf> {
    std::env::var_os("APPDATA").map(|a| PathBuf::from(a).join(r"Tencent\DeskGo\FencesDataFile.dat")).filter(|p| p.is_file())
}

fn marker_file() -> Option<PathBuf> {
    std::env::var_os("APPDATA").map(|a| PathBuf::from(a).join(r"WinRust\deskgo-import.txt"))
}

fn already_handled() -> bool {
    marker_file().is_some_and(|p| p.is_file())
}

fn mark_handled(result: &str) {
    if let Some(p) = marker_file() {
        if let Some(d) = p.parent() {
            let _ = fs::create_dir_all(d);
        }
        let _ = fs::write(p, result);
    }
}

fn rc4_apply(key: &[u8], data: &[u8]) -> Vec<u8> {
    let mut s = [0u8; 256];
    for (i, b) in s.iter_mut().enumerate() { *b = i as u8; }
    let mut j = 0u8;
    for i in 0..256 {
        j = j.wrapping_add(s[i]).wrapping_add(key[i % key.len()]);
        s.swap(i, j as usize);
    }
    let (mut i, mut j) = (0u8, 0u8);
    data.iter().map(|&b| {
        i = i.wrapping_add(1);
        j = j.wrapping_add(s[i as usize]);
        s.swap(i as usize, j as usize);
        b ^ s[(s[i as usize].wrapping_add(s[j as usize])) as usize]
    }).collect()
}

fn section<'a>(text: &'a str, name: &str) -> &'a str {
    let open = format!("<{name}>");
    let close = format!("</{name}>");
    let Some(start) = text.find(&open) else { return ""; };
    let rest = &text[start + open.len()..];
    let Some(end) = rest.find(&close) else { return ""; };
    &rest[..end]
}

/// CDATA records inside a section: `(tag, content)` for direct child tags that carry a CDATA body.
fn records(section: &str) -> Vec<(String, String)> {
    let mut out = Vec::new();
    let mut rest = section;
    while let Some(start) = rest.find('<') {
        let after = &rest[start + 1..];
        let Some(gt) = after.find('>') else { break; };
        let tag = after[..gt].trim();
        if tag.is_empty() || tag.starts_with('/') || tag.starts_with('!') || tag.ends_with('/') {
            rest = &after[gt + 1..];
            continue;
        }
        let close = format!("</{tag}>");
        let Some(end) = after.find(&close) else { break; };
        let inner = &after[gt + 1..end];
        if let Some(c0) = inner.find("<![CDATA[") {
            let body = &inner[c0 + 9..];
            if let Some(c1) = body.find("]]>") {
                out.push((tag.to_string(), body[..c1].to_string()));
            }
        }
        rest = &after[end + close.len()..];
    }
    out
}

fn i32_field(f: &[&str], i: usize) -> Option<i32> {
    f.get(i).and_then(|s| s.trim().parse::<i32>().ok())
}

/// Pure: decrypts `FencesDataFile.dat` and returns the named DeskGo boxes as import fences (one sheet each).
pub(crate) fn parse_groups(data: &[u8]) -> Result<Vec<ImportFence>, String> {
    let plain = rc4_apply(DESKGO_RC4_KEY, data);
    let text = String::from_utf8(plain).map_err(|_| "FencesDataFile.dat is not a DeskGo fence file".to_string())?;
    let clean = text.trim_end_matches('\0');
    let mut items_by_box: std::collections::HashMap<i32, Vec<(i32, String)>> = std::collections::HashMap::new();
    for (tag, raw) in records(section(clean, "ItemList")) {
        if tag != "Item" { continue; }
        let f: Vec<&str> = raw.split(SEP).collect();
        if f.len() < 5 { continue; }
        let Some(box_id) = i32_field(&f, 1) else { continue; };
        let order = i32_field(&f, 2).unwrap_or(0);
        let kind = i32_field(&f, 3).unwrap_or(0);
        if kind == 1 { continue; } // virtual namespace items such as the Recycle Bin are not desktop files
        let path = f[4].trim();
        if path.is_empty() { continue; }
        items_by_box.entry(box_id).or_default().push((order, path.to_string()));
    }
    let mut out = Vec::new();
    for (tag, raw) in records(section(clean, "BoxList")) {
        if tag != "Box" { continue; } // skip DeskGo helper boxes such as Box_ai_cloud
        let f: Vec<&str> = raw.split(SEP).collect();
        if f.len() < 6 { continue; }
        let Some(id) = i32_field(&f, 0) else { continue; };
        let name = f[1].trim();
        if name.is_empty() { continue; } // the full-screen root box holding unfiled desktop icons
        let normal = match (i32_field(&f, 2), i32_field(&f, 3), i32_field(&f, 4), i32_field(&f, 5)) {
            (Some(l), Some(t), Some(r), Some(b)) if r > l && b > t => Some((l, t, r, b)),
            _ => None,
        };
        let expanded = match (i32_field(&f, 19), i32_field(&f, 20), i32_field(&f, 21), i32_field(&f, 22)) {
            (Some(l), Some(t), Some(r), Some(b)) if r > l && b > t => Some((l, t, r, b)),
            _ => None,
        };
        let Some((l, t, r, b)) = expanded.or(normal) else { continue; };
        let mut list = items_by_box.remove(&id).unwrap_or_default();
        list.sort_by_key(|(order, _)| *order);
        let items: Vec<String> = list.into_iter().map(|(_, p)| p).take(MAX_ITEMS).collect();
        out.push(ImportFence {
            x: l, y: t, w: (r - l).max(1), h: (b - t).max(1),
            line: out.len() + 1,
            sheets: vec![ImportSheet { title: name.to_string(), items }],
        });
    }
    if out.is_empty() {
        return Err("no named fences were found in FencesDataFile.dat".into());
    }
    Ok(out)
}

/// Adds the DeskGo fences to the live fence list and creates their windows. Existing identical fences are skipped.
pub(crate) fn import_live(h: HWND) -> Result<Added, String> {
    let path = file_path().ok_or_else(|| "Tencent DeskGo data not found".to_string())?;
    let data = fs::read(&path).map_err(|e| format!("{}: {e}", path.display()))?;
    let desktop = desktop_names()?;
    let preview = preview_deskgo(&data, &desktop)?;
    let mut added = Added { fences: 0, tabs: 0, items: 0 };
    let mut new_indices = Vec::new();
    {
        let Ok(mut fences) = FENCES.lock() else { return Err("fence store is busy".into()); };
        let existing: Vec<String> = fences.iter().map(|f| save_text(std::slice::from_ref(f))).collect();
        for f in preview.fences {
            let text = save_text(std::slice::from_ref(&f));
            if existing.iter().any(|e| e == &text) { continue; }
            added.fences += 1;
            added.tabs += f.sheets.len();
            added.items += f.sheets.iter().map(|s| s.items.len()).sum::<usize>();
            fences.push(f);
            new_indices.push(fences.len() - 1);
        }
    }
    if added.fences > 0 {
        for i in new_indices { show(h, i); }
        save();
        reload_desktop(h);
    }
    Ok(added)
}

fn summary(added: &Added) -> String {
    let (fences, tabs, items) = (added.fences, added.tabs, added.items);
    if fences == 0 {
        tf!("Группы Tencent DeskGo уже импортированы: новых групп {fences}.",
            "The Tencent DeskGo fences are already imported: no new fences.",
            ar: "مجموعات Tencent DeskGo مستوردة بالفعل: لا توجد مجموعات جديدة.",
            ja: "Tencent DeskGo のフェンスは取り込み済みです。新しいフェンスはありません。",
            pt: "As cercas do Tencent DeskGo já foram importadas: nenhuma nova.",
            zh: "腾讯桌面整理的格子已经导入过了：没有新的收纳格。",
            cs: "Skupiny Tencent DeskGo jsou již importovány: žádné nové.",
            es: "Las vallas de Tencent DeskGo ya están importadas: no hay nuevas.",
            de: "Die Tencent-DeskGo-Gruppen sind bereits importiert: keine neuen.",
            fr: "Les groupes Tencent DeskGo sont déjà importés : aucun nouveau.",
            tr: "Tencent DeskGo grupları zaten içe aktarıldı: yeni grup yok.",
            tw: "騰訊桌面整理的格子已經匯入過了：沒有新的收納格。",
            ko: "Tencent DeskGo 펜스는 이미 가져왔습니다. 새 펜스가 없습니다.",
            uk: "Групи Tencent DeskGo вже імпортовано: нових немає.",
            pl: "Grupy Tencent DeskGo są już zaimportowane: brak nowych.")
    } else {
        tf!("Импортировано из Tencent DeskGo: групп {fences}, вкладок {tabs}, элементов {items}.",
            "Imported from Tencent DeskGo: {fences} fences, {tabs} tabs, {items} items.",
            ar: "تم الاستيراد من Tencent DeskGo: {fences} مجموعات، {tabs} علامات تبويب، {items} عناصر.",
            ja: "Tencent DeskGo からインポート: フェンス {fences}、タブ {tabs}、項目 {items}。",
            pt: "Importado do Tencent DeskGo: {fences} grupos, {tabs} abas, {items} itens.",
            zh: "已从腾讯桌面整理导入：{fences} 个收纳格，{tabs} 个标签，{items} 个项目。",
            cs: "Importováno z Tencent DeskGo: {fences} skupin, {tabs} karet, {items} položek.",
            es: "Importado desde Tencent DeskGo: {fences} grupos, {tabs} pestañas, {items} elementos.",
            de: "Aus Tencent DeskGo importiert: {fences} Gruppen, {tabs} Registerkarten, {items} Elemente.",
            fr: "Importé depuis Tencent DeskGo : {fences} groupes, {tabs} onglets, {items} éléments.",
            tr: "Tencent DeskGo'dan içe aktarıldı: {fences} grup, {tabs} sekme, {items} öğe.",
            tw: "已從騰訊桌面整理匯入：{fences} 個收納格，{tabs} 個分頁，{items} 個項目。",
            ko: "Tencent DeskGo에서 가져옴: 펜스 {fences}개, 탭 {tabs}개, 항목 {items}개.",
            uk: "Імпортовано з Tencent DeskGo: {fences} груп, {tabs} вкладок, {items} елементів.",
            pl: "Zaimportowano z Tencent DeskGo: {fences} grup, {tabs} kart, {items} elementów.")
    }
}

/// Right-click grammar: import now and report the result in a message box.
pub(crate) fn import_clicked(h: HWND) {
    match import_live(h) {
        Ok(added) => {
            mark_handled("imported");
            let text = summary(&added);
            unsafe { MessageBoxW(h, w(&text).as_ptr(), w("WinRust").as_ptr(), MB_ICONINFORMATION | MB_OK) };
        }
        Err(e) => {
            unsafe { MessageBoxW(h, w(&e).as_ptr(), w("WinRust").as_ptr(), MB_ICONWARNING | MB_OK) };
        }
    }
}

/// One-time desktop startup prompt when DeskGo's data file is present and was never offered before.
pub(crate) fn prompt_once(h: HWND) {
    if file_path().is_none() || already_handled() { return; }
    let question = t!("Найдены группы Tencent DeskGo. Импортировать их в группы WinRust?",
        "Tencent DeskGo desktop fences were found. Import them into WinRust fences now?",
        ar: "تم العثور على مجموعات Tencent DeskGo. استيرادها إلى مجموعات WinRust الآن؟",
        ja: "Tencent DeskGo のフェンスが見つかりました。今すぐ WinRust のフェンスに取り込みますか？",
        pt: "Foram encontradas cercas do Tencent DeskGo. Importar para as cercas do WinRust agora?",
        zh: "检测到腾讯桌面整理的格子，是否立即导入到 WinRust 收纳格？",
        cs: "Byly nalezeny skupiny Tencent DeskGo. Importovat je nyní do skupin WinRust?",
        es: "Se encontraron vallas de Tencent DeskGo. ¿Importarlas ahora a las vallas de WinRust?",
        de: "Tencent-DeskGo-Gruppen wurden gefunden. Jetzt in WinRust-Fences importieren?",
        fr: "Des groupes Tencent DeskGo ont été trouvés. Les importer maintenant dans les fences WinRust ?",
        tr: "Tencent DeskGo grupları bulundu. Şimdi WinRust çitlerine içe aktarılsın mı?",
        tw: "偵測到騰訊桌面整理的格子，是否立即匯入到 WinRust 收納格？",
        ko: "Tencent DeskGo 펜스를 찾았습니다. 지금 WinRust 펜스로 가져올까요?",
        uk: "Знайдено групи Tencent DeskGo. Імпортувати їх у групи WinRust зараз?",
        pl: "Znaleziono grupy Tencent DeskGo. Zaimportować je teraz do grup WinRust?");
    let answer = unsafe { MessageBoxW(h, w(question).as_ptr(), w("WinRust").as_ptr(), MB_YESNO | MB_ICONQUESTION | MB_SETFOREGROUND) };
    if answer == IDYES {
        match import_live(h) {
            Ok(added) => { mark_handled("imported"); let text = summary(&added); unsafe { MessageBoxW(h, w(&text).as_ptr(), w("WinRust").as_ptr(), MB_ICONINFORMATION | MB_OK) }; }
            Err(e) => {
                // Do not mark a failed import: the next Desktop start can offer it again after the file is fixed.
                unsafe { MessageBoxW(h, w(&e).as_ptr(), w("WinRust").as_ptr(), MB_ICONWARNING | MB_OK) };
            }
        }
    } else {
        mark_handled("skipped");
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn encrypt(plain: &str) -> Vec<u8> {
        let mut xml = plain.as_bytes().to_vec();
        xml.push(0);
        rc4_apply(DESKGO_RC4_KEY, &xml)
    }

    fn box_rec(id: &str, name: &str, l: i32, t: i32, r: i32, b: i32, exp: Option<(i32, i32, i32, i32)>) -> String {
        let mut f = vec![
            id.to_string(), name.to_string(), l.to_string(), t.to_string(), r.to_string(), b.to_string(),
            "0".into(), "0".into(), "3".into(), "1".into(), "0".into(), "0".into(), "0".into(), "0".into(),
            "0".into(), "0".into(), "0".into(), "0".into(), "0".into(),
        ];
        let (el, et, er, eb) = exp.unwrap_or((0, 0, 0, 0));
        f.extend([el.to_string(), et.to_string(), er.to_string(), eb.to_string(), String::new()]);
        f.join(SEP)
    }

    #[test]
    fn decrypts_named_boxes_items_and_prefers_the_expanded_rect() {
        let content = format!(
            "<?xml version=\"1.0\" encoding=\"UTF-8\" ?>\n<root>\n<BoxList>\n\
             <Box><BoxDesc><![CDATA[{}]]></BoxDesc></Box>\n\
             <Box><BoxDesc><![CDATA[{}]]></BoxDesc></Box>\n\
             <Box_ai_cloud><BoxDesc><![CDATA[{}]]></BoxDesc></Box_ai_cloud>\n\
             <Box><BoxDesc><![CDATA[{}]]></BoxDesc></Box>\n\
             </BoxList>\n<BoxListScreenInfo></BoxListScreenInfo>\n<ItemList>\n\
             <Item><ItemDesc><![CDATA[Files<|>10<|>1<|>2<|>C:\\Users\\me\\Desktop\\Files.lnk<|>0]]></ItemDesc></Item>\n\
             <Item><ItemDesc><![CDATA[Notes<|>10<|>0<|>4<|>C:\\Users\\me\\Desktop\\Notes.txt<|>0]]></ItemDesc></Item>\n\
             <Item><ItemDesc><![CDATA[Recycle Bin<|>10<|>2<|>1<|>::{{645FF040-5081-101B-9F08-00AA002F954E}}<|>0]]></ItemDesc></Item>\n\
             <Item><ItemDesc><![CDATA[Other<|>11<|>0<|>2<|>C:\\Users\\me\\Desktop\\Other.lnk<|>0]]></ItemDesc></Item>\n\
             <Item><ItemDesc><![CDATA[Unfiled<|>1<|>0<|>2<|>C:\\Users\\me\\Desktop\\Unfiled.lnk<|>0]]></ItemDesc></Item>\n\
             </ItemList>\n</root>",
            box_rec("1", "", 0, 0, 1920, 1080, None),
            box_rec("10", "Work", 100, 100, 400, 140, Some((100, 100, 400, 360))),
            box_rec("12", "Cloud", 10, 10, 50, 50, None),
            box_rec("11", "Other", 10, 10, 50, 50, None),
        );
        let data = encrypt(&content);
        let groups = parse_groups(&data).unwrap();
        assert_eq!(groups.len(), 2, "unnamed root and cloud boxes are skipped");
        assert_eq!(groups[0].sheets[0].title, "Work");
        assert_eq!((groups[0].x, groups[0].y, groups[0].w, groups[0].h), (100, 100, 300, 260));
        assert_eq!(groups[0].sheets[0].items, [
            r"C:\Users\me\Desktop\Notes.txt",
            r"C:\Users\me\Desktop\Files.lnk",
        ]);
        let desktop: Vec<String> = ["Files.lnk", "Notes.txt", "Other.lnk", "Unfiled.lnk"].iter().map(|s| s.to_string()).collect();
        let p = preview_deskgo(&data, &desktop).unwrap();
        assert_eq!(p.fences.len(), 2);
        assert_eq!(p.fences[0].sheets[0].items, ["Notes.txt", "Files.lnk"]);
        assert_eq!(p.fences[1].sheets[0].items, ["Other.lnk"]);
        assert_eq!((p.items, p.matched, p.unmatched.len()), (3, 3, 0));
        assert_eq!(groups[0].line, 1);
    }

    #[test]
    fn junk_data_fails_cleanly() {
        assert!(parse_groups(b"not a deskgo file").is_err());
        assert!(parse_groups(&rc4_apply(DESKGO_RC4_KEY, b"hello")).is_err());
    }
}
