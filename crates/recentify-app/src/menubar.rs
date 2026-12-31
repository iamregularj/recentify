//! 메뉴 막대 아이콘과 설정 메뉴.
//! 메뉴는 열릴 때마다 설정 파일을 읽어 새로 만든다. 설정을 메모리에 들고 있지 않는다.

use crate::settings;
use objc2::rc::Retained;
use objc2::runtime::{AnyObject, ProtocolObject, Sel};
use objc2::{define_class, msg_send, sel, MainThreadMarker, MainThreadOnly};
use objc2_app_kit::{
    NSAlert, NSApplication, NSButton, NSColor, NSControlStateValueOff, NSControlStateValueOn, NSEventModifierFlags,
    NSFont, NSImage, NSMenu, NSMenuDelegate, NSMenuItem, NSModalResponseOK, NSOpenPanel, NSStatusBar, NSStatusItem,
    NSTextField, NSView, NSWorkspace,
};
use objc2_foundation::{NSArray, NSData, NSObject, NSObjectProtocol, NSPoint, NSRect, NSSize, NSString, NSURL};
use recentify_core::config::Config;
use recentify_core::lang::{current, tr, Lang};
use recentify_core::SortKey;
use std::cell::RefCell;
use std::path::{Path, PathBuf};

/// 템플릿 이미지(검정과 투명도만). 시스템이 메뉴 막대의 밝기에 맞춰 칠한다. assets/icon/potato.py가 만든다.
static GLYPH: &[u8] = include_bytes!("../../../assets/icon/menubar@2x.png");

struct State {
    _item: Retained<NSStatusItem>,
    _menu: Retained<NSMenu>,
    _target: Retained<Target>,
}

thread_local! {
    static STATE: RefCell<Option<State>> = const { RefCell::new(None) };
}

define_class!(
    #[unsafe(super(NSObject))]
    #[thread_kind = MainThreadOnly]
    #[name = "RecentifyMenuTarget"]
    struct Target;

    unsafe impl NSObjectProtocol for Target {}

    unsafe impl NSMenuDelegate for Target {
        #[unsafe(method(menuNeedsUpdate:))]
        fn menu_needs_update(&self, menu: &NSMenu) {
            rebuild(menu, self);
        }
    }

    impl Target {
        #[unsafe(method(openPicker:))]
        fn open_picker(&self, _sender: Option<&AnyObject>) {
            // 메뉴가 완전히 닫힌 뒤에 연다. 그래야 경로가 들어갈 앱이 다시 맨 앞에 온다.
            crate::after_ms(120, Box::new(crate::on_hotkey));
        }

        #[unsafe(method(addFolder:))]
        fn add_folder(&self, _sender: Option<&AnyObject>) {
            choose_and_add(self.mtm());
        }

        #[unsafe(method(toggleRecursive:))]
        fn toggle_recursive(&self, sender: &NSMenuItem) {
            if let Some(path) = represented_path(sender) {
                apply(self.mtm(), |c| {
                    let on = c.folders.iter().find(|f| f.path == path).map(|f| f.recursive).unwrap_or(false);
                    c.add(&path, !on);
                });
            }
        }

        #[unsafe(method(removeFolder:))]
        fn remove_folder(&self, sender: &NSMenuItem) {
            if let Some(path) = represented_path(sender) {
                apply(self.mtm(), |c| {
                    c.remove(&path);
                });
            }
        }

        #[unsafe(method(revealFolder:))]
        fn reveal_folder(&self, sender: &NSMenuItem) {
            if let Some(path) = represented_path(sender) {
                reveal(&path);
            }
        }

        #[unsafe(method(setSort:))]
        fn set_sort(&self, sender: &NSMenuItem) {
            let key = match sender.tag() {
                1 => SortKey::Added,
                2 => SortKey::Modified,
                _ => SortKey::Activity,
            };
            apply(self.mtm(), |c| c.sort = key);
        }

        #[unsafe(method(openSettings:))]
        fn open_settings(&self, _sender: Option<&AnyObject>) {
            // 메뉴가 닫힌 뒤에 연다.
            crate::after_ms(
                50,
                Box::new(|| {
                    if let Some(mtm) = MainThreadMarker::new() {
                        crate::prefs::show(mtm, true);
                    }
                }),
            );
        }

        #[unsafe(method(revealConfig:))]
        fn reveal_config(&self, _sender: Option<&AnyObject>) {
            reveal_config();
        }

        #[unsafe(method(quit:))]
        fn quit(&self, _sender: Option<&AnyObject>) {
            NSApplication::sharedApplication(self.mtm()).terminate(None);
        }
    }
);

/// 설정 파일을 Finder에서 보여 준다. 아직 저장한 적이 없으면 설정 파일이 들어갈 폴더를 보여 준다.
pub fn reveal_config() {
    if let Some(path) = recentify_core::config::default_path() {
        let target = if path.exists() { path } else { path.parent().map(Path::to_path_buf).unwrap_or(path) };
        reveal(&target);
    }
}

/// 메뉴 막대에서 아이콘을 내린다. 없으면 아무것도 하지 않는다.
pub fn remove() {
    if let Some(state) = STATE.with(|s| s.borrow_mut().take()) {
        NSStatusBar::systemStatusBar().removeStatusItem(&state._item);
    }
}

fn tooltip() -> &'static str {
    tr("Recentify — 최근 파일 넣기", "Recentify — insert recent files", "Recentify — 最近のファイルを挿入")
}

/// 언어가 바뀌었을 때 아이콘의 도움말을 새 언어로 바꾼다. 메뉴는 열 때마다 새로 만드므로 따로 할 일이 없다.
pub fn retitle(mtm: MainThreadMarker) {
    STATE.with(|s| {
        if let Some(button) = s.borrow().as_ref().and_then(|s| s._item.button(mtm)) {
            button.setToolTip(Some(&NSString::from_str(tooltip())));
        }
    });
}

/// 메뉴 막대에 아이콘을 올린다. 이미 있으면 아무것도 하지 않는다.
pub fn install(mtm: MainThreadMarker) {
    if STATE.with(|s| s.borrow().is_some()) {
        return;
    }
    let item = NSStatusBar::systemStatusBar().statusItemWithLength(-1.0); // NSVariableStatusItemLength
    if let Some(button) = item.button(mtm) {
        match NSImage::initWithData(<NSImage as objc2::AllocAnyThread>::alloc(), &NSData::with_bytes(GLYPH)) {
            Some(image) => {
                image.setSize(NSSize::new(18.0, 18.0));
                image.setTemplate(true);
                button.setImage(Some(&image));
            }
            None => button.setTitle(&NSString::from_str("Recentify")),
        }
        button.setToolTip(Some(&NSString::from_str(tooltip())));
    }
    let target: Retained<Target> = unsafe { msg_send![Target::alloc(mtm), init] };
    let menu = NSMenu::initWithTitle(NSMenu::alloc(mtm), &NSString::from_str("Recentify"));
    menu.setAutoenablesItems(false);
    menu.setDelegate(Some(ProtocolObject::from_ref(&*target)));
    item.setMenu(Some(&menu));
    STATE.with(|s| *s.borrow_mut() = Some(State { _item: item, _menu: menu, _target: target }));
}

fn item(mtm: MainThreadMarker, target: &Target, title: &str, action: Option<Sel>, key: &str) -> Retained<NSMenuItem> {
    let it = unsafe {
        NSMenuItem::initWithTitle_action_keyEquivalent(
            NSMenuItem::alloc(mtm),
            &NSString::from_str(title),
            action,
            &NSString::from_str(key),
        )
    };
    if action.is_some() {
        unsafe { it.setTarget(Some(target)) };
    } else {
        it.setEnabled(false);
    }
    it
}

/// 누를 수 없지만 흐리지 않은 줄(버전과 메모리).
/// 비활성 항목은 글자색을 정해도 흐리게 그려져서, 글자를 직접 올린 보기로 그린다. 올려도 강조되지 않고 눌러도 아무 일이 없다.
fn plain_row(mtm: MainThreadMarker, target: &Target, title: &str) -> Retained<NSMenuItem> {
    // 다른 항목의 글자가 시작하는 자리와 줄 높이.
    const INSET: f64 = 14.0;
    const HEIGHT: f64 = 24.0;
    let it = item(mtm, target, title, None, "");
    let label = NSTextField::labelWithString(&NSString::from_str(title), mtm);
    label.setFont(Some(&NSFont::menuFontOfSize(0.0)));
    label.setTextColor(Some(&NSColor::labelColor()));
    label.sizeToFit();
    let size = label.frame().size;
    let view = NSView::initWithFrame(
        NSView::alloc(mtm),
        NSRect::new(NSPoint::new(0.0, 0.0), NSSize::new(size.width + 2.0 * INSET, HEIGHT)),
    );
    label.setFrameOrigin(NSPoint::new(INSET, ((HEIGHT - size.height) / 2.0).round()));
    view.addSubview(&label);
    it.setView(Some(&view));
    it
}

/// 하위 메뉴를 여는 항목. 자체 동작은 없지만 활성 상태여야 하위 메뉴가 열린다.
fn parent(mtm: MainThreadMarker, target: &Target, title: &str, submenu: &NSMenu) -> Retained<NSMenuItem> {
    let it = item(mtm, target, title, None, "");
    it.setEnabled(true);
    it.setSubmenu(Some(submenu));
    it
}

fn with_path(it: &NSMenuItem, path: &Path) {
    let s = NSString::from_str(&path.to_string_lossy());
    unsafe { it.setRepresentedObject(Some(&s)) };
}

fn represented_path(it: &NSMenuItem) -> Option<PathBuf> {
    let obj = it.representedObject()?;
    let s = obj.downcast_ref::<NSString>()?;
    Some(PathBuf::from(s.to_string()))
}

fn check(on: bool) -> isize {
    if on {
        NSControlStateValueOn
    } else {
        NSControlStateValueOff
    }
}

pub fn tilde(path: &Path) -> String {
    let p = path.to_string_lossy();
    match std::env::var("HOME") {
        Ok(home) => recentify_core::labels::home_relative(&p, &home),
        Err(_) => p.into_owned(),
    }
}

/// 메뉴 항목 옆에 단축키를 표시하기 위한 키 글자와 보조 키.
fn menu_key(h: recentify_core::hotkey::Hotkey) -> (String, NSEventModifierFlags) {
    use recentify_core::hotkey::Key;
    let key = match h.key {
        Key::Char(c) => c.to_ascii_lowercase().to_string(), // 대문자로 주면 시스템이 ⇧를 덧붙여 표시한다.
        Key::Space => " ".to_string(),
        Key::Tab => "\t".to_string(),
        Key::Escape => "\u{1b}".to_string(),
    };
    let mut mask = NSEventModifierFlags::empty();
    for (on, flag) in [
        (h.ctrl, NSEventModifierFlags::Control),
        (h.alt, NSEventModifierFlags::Option),
        (h.cmd, NSEventModifierFlags::Command),
        (h.shift, NSEventModifierFlags::Shift),
    ] {
        if on {
            mask |= flag;
        }
    }
    (key, mask)
}

/// 정렬 기준의 이름. 메뉴와 설정 창이 같이 쓴다.
pub fn sort_title(key: SortKey) -> &'static str {
    match key {
        SortKey::Activity => tr(
            "최근 활동(추가와 수정 중 최근)",
            "Recent Activity (latest of added and modified)",
            "最近のアクティビティ（追加と変更の新しい方）",
        ),
        SortKey::Added => tr("추가된 날짜", "Date Added", "追加日"),
        SortKey::Modified => tr("수정 시각", "Date Modified", "変更日"),
    }
}

/// 메뉴에서 폴더 목록을 여는 줄의 이름.
fn folders_title(count: usize, saved: bool, lang: Lang) -> String {
    match (count, saved, lang) {
        (0, _, Lang::Ko) => "추적 폴더 없음".to_string(),
        (n, true, Lang::Ko) => format!("추적 폴더 {n}개"),
        (n, false, Lang::Ko) => format!("추적 폴더 {n}개(처음 제안)"),
        (0, _, Lang::En) => "No Watched Folders".to_string(),
        (1, true, Lang::En) => "1 Watched Folder".to_string(),
        (n, true, Lang::En) => format!("{n} Watched Folders"),
        (n, false, Lang::En) => format!("{n} Watched Folders (suggested)"),
        (0, _, Lang::Ja) => "監視フォルダなし".to_string(),
        (n, true, Lang::Ja) => format!("監視フォルダ {n}個"),
        (n, false, Lang::Ja) => format!("監視フォルダ {n}個（初期候補）"),
    }
}

fn rebuild(menu: &NSMenu, target: &Target) {
    let mtm = target.mtm();
    let loaded = settings::load();
    // 설정 파일이나 명령줄로 바꾼 언어도 메뉴를 열 때 따른다.
    if loaded.error.is_none() {
        crate::locale::apply(loaded.config.language);
    }
    let pick_title = tr("최근 파일 고르기", "Pick a Recent File", "最近のファイルを選ぶ");
    menu.removeAllItems();

    // 옆에 적는 단축키는 기본값이 아니라 이 실행이 등록한 조합이다.
    let open = match crate::hotkey::active().map(menu_key) {
        Some((key, mask)) => {
            let it = item(mtm, target, pick_title, Some(sel!(openPicker:)), &key);
            it.setKeyEquivalentModifierMask(mask);
            it
        }
        None => item(mtm, target, pick_title, Some(sel!(openPicker:)), ""),
    };
    menu.addItem(&open);
    menu.addItem(&NSMenuItem::separatorItem(mtm));

    if let Some(error) = &loaded.error {
        menu.addItem(&item(mtm, target, error, None, ""));
    } else {
        // 폴더 목록은 하위 메뉴에 둔다. 폴더가 늘어도 메뉴의 길이는 그대로다.
        let folders = NSMenu::initWithTitle(NSMenu::alloc(mtm), &NSString::new());
        folders.setAutoenablesItems(false);
        let grouped = loaded.config.groups().len() > 1;
        for f in &loaded.config.folders {
            let exists = f.path.is_dir();
            let mut title = tilde(&f.path);
            if grouped {
                title.push_str(&format!("  · {} {}", tr("그룹", "group", "グループ"), f.group));
            }
            if f.recursive {
                title.push_str(tr("  · 하위 폴더 포함", "  · with subfolders", "  · サブフォルダを含む"));
            }
            if !exists {
                title.push_str(tr("  · 찾을 수 없음", "  · not found", "  · 見つかりません"));
            }
            let sub = NSMenu::initWithTitle(NSMenu::alloc(mtm), &NSString::new());
            sub.setAutoenablesItems(false);
            let recursive = item(
                mtm,
                target,
                tr("하위 폴더 포함", "Include Subfolders", "サブフォルダを含める"),
                Some(sel!(toggleRecursive:)),
                "",
            );
            recursive.setState(check(f.recursive));
            let show = item(
                mtm,
                target,
                tr("Finder에서 보기", "Show in Finder", "Finderに表示"),
                Some(sel!(revealFolder:)),
                "",
            );
            show.setEnabled(exists);
            let remove = item(mtm, target, tr("등록 해제", "Remove", "登録解除"), Some(sel!(removeFolder:)), "");
            for it in [&recursive, &show, &remove] {
                with_path(it, &f.path);
            }
            sub.addItem(&recursive);
            sub.addItem(&show);
            sub.addItem(&NSMenuItem::separatorItem(mtm));
            sub.addItem(&remove);
            folders.addItem(&parent(mtm, target, &title, &sub));
        }
        if !loaded.config.folders.is_empty() {
            folders.addItem(&NSMenuItem::separatorItem(mtm));
        }
        folders.addItem(&item(
            mtm,
            target,
            tr("폴더 추가…", "Add Folder…", "フォルダを追加…"),
            Some(sel!(addFolder:)),
            "",
        ));
        let heading = folders_title(loaded.config.folders.len(), loaded.saved, current());
        menu.addItem(&parent(mtm, target, &heading, &folders));

        let sub = NSMenu::initWithTitle(NSMenu::alloc(mtm), &NSString::new());
        sub.setAutoenablesItems(false);
        for (tag, key, title) in [
            (0, SortKey::Activity, sort_title(SortKey::Activity)),
            (1, SortKey::Added, sort_title(SortKey::Added)),
            (2, SortKey::Modified, sort_title(SortKey::Modified)),
        ] {
            let it = item(mtm, target, title, Some(sel!(setSort:)), "");
            it.setTag(tag);
            it.setState(check(loaded.config.sort == key));
            sub.addItem(&it);
        }
        menu.addItem(&parent(mtm, target, tr("기본 정렬", "Default Sort", "デフォルトの並び順"), &sub));
    }
    let prefs = item(mtm, target, tr("설정…", "Settings…", "設定…"), Some(sel!(openSettings:)), ",");
    prefs.setKeyEquivalentModifierMask(NSEventModifierFlags::Command);
    menu.addItem(&prefs);
    menu.addItem(&item(
        mtm,
        target,
        tr("설정 파일 보기", "Show Settings File", "設定ファイルを表示"),
        Some(sel!(revealConfig:)),
        "",
    ));
    menu.addItem(&NSMenuItem::separatorItem(mtm));
    // 메모리는 메뉴를 여는 지금 한 번만 잰다.
    let version = crate::mem::version_line(env!("CARGO_PKG_VERSION"), crate::mem::footprint(), current());
    menu.addItem(&plain_row(mtm, target, &version));
    menu.addItem(&item(mtm, target, tr("Recentify 종료", "Quit Recentify", "Recentifyを終了"), Some(sel!(quit:)), "q"));
}

/// 설정을 고쳐 저장한다. 실패하면 이유를 알린다.
pub fn apply(mtm: MainThreadMarker, change: impl FnOnce(&mut Config)) {
    let mut folders = None;
    let edited = settings::edit(|c| {
        let before = c.folders.clone();
        change(c);
        // 정렬이나 언어만 바꿨을 때는 폴더를 다시 훑지 않는다.
        folders = (c.folders != before).then(|| c.folders.clone());
    });
    if let Err(message) = edited {
        alert(
            mtm,
            tr("설정을 바꾸지 못했습니다", "Could not change the setting", "設定を変更できませんでした"),
            &message,
        );
        return;
    }
    // 큰 폴더를 새로 등록했으면 첫 호출을 기다리지 않고 색인을 채우기 시작한다.
    if let Some(folders) = folders {
        crate::indexer::warm(folders);
    }
}

fn alert(mtm: MainThreadMarker, title: &str, detail: &str) {
    let a = NSAlert::new(mtm);
    a.setMessageText(&NSString::from_str(title));
    a.setInformativeText(&NSString::from_str(detail));
    NSApplication::sharedApplication(mtm).activate();
    a.runModal();
}

fn reveal(path: &Path) {
    let url = NSURL::fileURLWithPath(&NSString::from_str(&path.to_string_lossy()));
    NSWorkspace::sharedWorkspace().activateFileViewerSelectingURLs(&NSArray::from_retained_slice(&[url]));
}

/// Finder 폴더 선택기로 폴더를 고르게 하고 등록한다.
pub fn choose_and_add(mtm: MainThreadMarker) {
    let panel = NSOpenPanel::openPanel(mtm);
    panel.setCanChooseDirectories(true);
    panel.setCanChooseFiles(false);
    panel.setAllowsMultipleSelection(true);
    panel.setPrompt(Some(&NSString::from_str(tr("추가", "Add", "追加"))));
    panel.setMessage(Some(&NSString::from_str(tr(
        "Recentify가 최근 파일을 찾을 폴더를 고릅니다.",
        "Choose the folders Recentify should watch.",
        "Recentifyが最近のファイルを探すフォルダを選択します。",
    ))));
    let recursive: Retained<NSButton> = unsafe {
        NSButton::checkboxWithTitle_target_action(
            &NSString::from_str(tr(
                "하위 폴더의 파일도 포함",
                "Include files in subfolders",
                "サブフォルダのファイルも含める",
            )),
            None,
            None,
            mtm,
        )
    };
    recursive.setState(NSControlStateValueOn); // 추가하는 폴더는 하위 폴더까지 보는 것이 기본이다
    panel.setAccessoryView(Some(&recursive));
    panel.setAccessoryViewDisclosed(true);
    NSApplication::sharedApplication(mtm).activate();
    if panel.runModal() != NSModalResponseOK {
        return;
    }
    let include = recursive.state() == NSControlStateValueOn;
    let paths: Vec<PathBuf> =
        panel.URLs().iter().filter_map(|u| u.path()).map(|p| PathBuf::from(p.to_string())).collect();
    if paths.is_empty() {
        return;
    }
    apply(mtm, |c| {
        for p in &paths {
            c.add(p, include);
        }
    });
}

#[cfg(test)]
mod tests {
    use super::*;
    use recentify_core::hotkey::Hotkey;

    /// 폴더 목록은 한 줄로 접혀 있고, 그 줄은 개수만 알려 준다(폴더를 추가할수록 메뉴가 길어지던 문제).
    #[test]
    fn folder_row_names_only_the_count() {
        assert_eq!(folders_title(0, true, Lang::Ko), "추적 폴더 없음");
        assert_eq!(folders_title(0, false, Lang::Ko), "추적 폴더 없음");
        assert_eq!(folders_title(3, true, Lang::Ko), "추적 폴더 3개");
        assert_eq!(folders_title(2, false, Lang::Ko), "추적 폴더 2개(처음 제안)");
        assert_eq!(folders_title(0, true, Lang::En), "No Watched Folders");
        assert_eq!(folders_title(1, true, Lang::En), "1 Watched Folder");
        assert_eq!(folders_title(3, true, Lang::En), "3 Watched Folders");
        assert_eq!(folders_title(2, false, Lang::En), "2 Watched Folders (suggested)");
        assert_eq!(folders_title(0, true, Lang::Ja), "監視フォルダなし");
        assert_eq!(folders_title(3, true, Lang::Ja), "監視フォルダ 3個");
        assert_eq!(folders_title(2, false, Lang::Ja), "監視フォルダ 2個（初期候補）");
    }

    /// 메뉴에 적는 단축키는 설정한 조합 그대로다(⌘D로 바꿨는데 ⌘⇧U로 나오던 문제).
    #[test]
    fn menu_shows_the_configured_hotkey() {
        let (key, mask) = menu_key(Hotkey::parse("cmd+d").unwrap());
        assert_eq!(key, "d");
        assert_eq!(mask, NSEventModifierFlags::Command);

        let (key, mask) = menu_key(Hotkey::default());
        assert_eq!(key, "r");
        assert_eq!(mask, NSEventModifierFlags::Option);

        let (key, mask) = menu_key(Hotkey::parse("cmd+shift+u").unwrap());
        assert_eq!(key, "u");
        assert_eq!(mask, NSEventModifierFlags::Command | NSEventModifierFlags::Shift);

        let (key, mask) = menu_key(Hotkey::parse("ctrl+alt+space").unwrap());
        assert_eq!(key, " ");
        assert_eq!(mask, NSEventModifierFlags::Control | NSEventModifierFlags::Option);
    }
}
