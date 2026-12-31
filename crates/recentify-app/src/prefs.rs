//! 설정 창. 설정 파일을 직접 고치지 않고 모든 설정을 바꾸는 창이다.
//! 열 때 만들고 닫으면 내린다. 바꾼 내용은 바로 설정 파일에 저장한다.

use crate::{menubar, settings};
use block2::RcBlock;
use objc2::rc::Retained;
use objc2::runtime::{AnyObject, ProtocolObject};
use objc2::{define_class, msg_send, sel, MainThreadMarker, MainThreadOnly, Message};
use objc2_app_kit::{
    NSAlert, NSApplication, NSBackingStoreType, NSBorderType, NSButton, NSColor, NSControlSize, NSControlStateValueOff,
    NSControlStateValueOn, NSEvent, NSEventMask, NSEventModifierFlags, NSFont, NSGridCellPlacement, NSGridRowAlignment,
    NSGridView, NSLayoutAttribute, NSLayoutConstraintOrientation, NSLineBreakMode, NSMenuItem, NSModalResponseOK,
    NSOpenPanel, NSPopUpButton, NSScrollView, NSStackView, NSTextField, NSUserInterfaceLayoutOrientation, NSView,
    NSWindow, NSWindowDelegate, NSWindowStyleMask, NSWorkspace,
};
use objc2_foundation::{
    NSArray, NSEdgeInsets, NSNotification, NSObject, NSObjectProtocol, NSPoint, NSRect, NSSize, NSString, NSURL,
};
use recentify_core::hotkey::Hotkey;
use recentify_core::lang::{current, tr, Lang, Language};
use recentify_core::SortKey;
use std::cell::RefCell;
use std::path::PathBuf;
use std::ptr::NonNull;

const MARGIN: f64 = 20.0;
/// 추적 폴더 목록 상자의 크기. 폴더가 늘어도 창은 길어지지 않고 상자 안에서 스크롤한다.
const LIST_W: f64 = 440.0;
const LIST_H: f64 = 118.0;
const ACCESSIBILITY_PANE: &str = "x-apple.systempreferences:com.apple.preference.security?Privacy_Accessibility";

struct Ui {
    window: Retained<NSWindow>,
    content: Retained<NSView>,
    monitor: Option<Retained<AnyObject>>,
    error: Retained<NSTextField>,
    /// 단축키 줄의 설명. 지금 팝업을 여는 키를 적는다.
    hotkey_note: Retained<NSTextField>,
    keys: Retained<NSButton>,
    folders: Retained<NSStackView>,
    add_folder: Retained<NSButton>,
    sort: Retained<NSPopUpButton>,
    icon: Retained<NSButton>,
    /// 로그인할 때 시작. 상태는 시스템의 로그인 항목에서 읽는다.
    login: Retained<NSButton>,
    language: Retained<NSPopUpButton>,
    access: Retained<NSTextField>,
    access_button: Retained<NSButton>,
    /// 폴더 행 컨트롤의 tag가 가리키는 경로.
    paths: Vec<PathBuf>,
}

thread_local! {
    static UI: RefCell<Option<Ui>> = const { RefCell::new(None) };
    /// 컨트롤의 동작과 창 알림을 받는 객체. 한 번 만들어 계속 쓴다.
    static TARGET: RefCell<Option<Retained<Target>>> = const { RefCell::new(None) };
    /// 닫히는 중인 창. 닫기 처리가 끝난 다음 차례에 내린다.
    static CLOSING: RefCell<Vec<Ui>> = const { RefCell::new(Vec::new()) };
}

define_class!(
    #[unsafe(super(NSObject))]
    #[thread_kind = MainThreadOnly]
    #[name = "RecentifySettingsTarget"]
    struct Target;

    unsafe impl NSObjectProtocol for Target {}

    unsafe impl NSWindowDelegate for Target {
        #[unsafe(method(windowWillClose:))]
        fn window_will_close(&self, _n: &NSNotification) {
            closed();
        }

        #[unsafe(method(windowDidBecomeKey:))]
        fn window_did_become_key(&self, _n: &NSNotification) {
            // 시스템 설정에서 권한을 주고 돌아왔을 수 있다.
            refresh(self.mtm());
        }
    }

    impl Target {
        /// 팝업 안에서 쓰는 키를 보고 바꾸는 창을 연다.
        #[unsafe(method(openKeys:))]
        fn open_keys(&self, _sender: Option<&AnyObject>) {
            crate::keyswin::show(self.mtm(), true);
        }

        #[unsafe(method(toggleRecursive:))]
        fn toggle_recursive(&self, sender: &NSButton) {
            if let Some(path) = path_for(sender.tag()) {
                let on = sender.state() == NSControlStateValueOn;
                menubar::apply(self.mtm(), |c| {
                    c.add(&path, on);
                });
            }
            refresh(self.mtm());
        }

        #[unsafe(method(setFolderGroup:))]
        fn set_folder_group(&self, sender: &NSPopUpButton) {
            if let Some(path) = path_for(sender.tag()) {
                let group = sender.indexOfSelectedItem() as u8 + 1;
                menubar::apply(self.mtm(), |c| {
                    c.set_group(&path, group);
                });
            }
            refresh(self.mtm());
        }

        /// 제외 메뉴의 ‘제외할 폴더 고르기…’. 항목의 tag가 폴더 줄 번호다.
        #[unsafe(method(excludeSubfolders:))]
        fn exclude_subfolders(&self, sender: &NSMenuItem) {
            if let Some(path) = path_for(sender.tag()) {
                choose_excluded(self.mtm(), &path);
            }
            refresh(self.mtm());
        }

        /// 제외 메뉴에서 제외한 폴더를 고르면 다시 포함한다. tag는 줄 번호이고, 다시 포함할 폴더는 항목에 적어 둔
        /// 상대 경로로 찾는다(순번으로 찾으면 창이 열린 사이에 목록이 바뀌었을 때 다른 폴더를 고르게 된다).
        #[unsafe(method(includeSubfolder:))]
        fn include_subfolder(&self, sender: &NSMenuItem) {
            let rel = sender.representedObject().and_then(|o| o.downcast::<NSString>().ok()).map(|s| s.to_string());
            if let (Some(path), Some(rel)) = (path_for(sender.tag()), rel) {
                menubar::apply(self.mtm(), |c| {
                    c.include(&path, &rel);
                });
            }
            refresh(self.mtm());
        }

        #[unsafe(method(removeFolder:))]
        fn remove_folder(&self, sender: &NSButton) {
            if let Some(path) = path_for(sender.tag()) {
                menubar::apply(self.mtm(), |c| {
                    c.remove(&path);
                });
            }
            refresh(self.mtm());
        }

        #[unsafe(method(addFolder:))]
        fn add_folder(&self, _sender: Option<&AnyObject>) {
            menubar::choose_and_add(self.mtm());
            refresh(self.mtm());
        }

        #[unsafe(method(setSort:))]
        fn set_sort(&self, sender: &NSPopUpButton) {
            let key = match sender.indexOfSelectedItem() {
                1 => SortKey::Added,
                2 => SortKey::Modified,
                _ => SortKey::Activity,
            };
            menubar::apply(self.mtm(), |c| c.sort = key);
            refresh(self.mtm());
        }

        #[unsafe(method(toggleIcon:))]
        fn toggle_icon(&self, sender: &NSButton) {
            let on = sender.state() == NSControlStateValueOn;
            menubar::apply(self.mtm(), |c| c.menu_bar_icon = on);
            // 저장된 값대로 바로 올리거나 내린다.
            let loaded = settings::load();
            if loaded.error.is_none() && loaded.config.menu_bar_icon {
                menubar::install(self.mtm());
            } else if loaded.error.is_none() {
                menubar::remove();
            }
            refresh(self.mtm());
        }

        #[unsafe(method(toggleLogin:))]
        fn toggle_login(&self, sender: &NSButton) {
            let on = sender.state() == NSControlStateValueOn;
            if let Err(e) = crate::login::set(on) {
                eprintln!("recentify: login item: {e}");
            }
            // 사용자가 시스템 설정에서 꺼 둔 항목은 앱이 다시 켤 수 없다. 그 화면을 열어 준다.
            if on && crate::login::status() == crate::login::Status::NeedsApproval {
                crate::login::open_settings();
            }
            refresh(self.mtm());
        }

        #[unsafe(method(setLanguage:))]
        fn set_language(&self, sender: &NSPopUpButton) {
            let language = match sender.indexOfSelectedItem() {
                1 => Language::En,
                2 => Language::Ko,
                3 => Language::Ja,
                _ => Language::System,
            };
            menubar::apply(self.mtm(), |c| c.language = language);
            let loaded = settings::load();
            if loaded.error.is_some() || loaded.config.language != language {
                refresh(self.mtm());
                return;
            }
            crate::locale::apply(language);
            menubar::retitle(self.mtm());
            // 단축키 창의 글자는 열 때의 언어라 닫아 둔다.
            crate::keyswin::close();
            if std::env::var_os("RECENTIFY_TRACE").is_some() {
                eprintln!("language={:?} shown={:?}", language, current());
            }
            // 이 창의 글자를 새 언어로 바꾸려면 창을 다시 만든다. 지금은 컨트롤의 동작 안이라 다음 차례에 한다.
            crate::after_ms(
                0,
                Box::new(|| {
                    if let Some(mtm) = MainThreadMarker::new() {
                        reopen(mtm);
                    }
                }),
            );
        }

        #[unsafe(method(openAccessibility:))]
        fn open_accessibility(&self, _sender: Option<&AnyObject>) {
            // 권한이 없으면 먼저 macOS에 요청해, 시스템 설정의 목록에 Recentify가 나타나게 한다.
            crate::paste::request_access();
            if let Some(url) = NSURL::URLWithString(&NSString::from_str(ACCESSIBILITY_PANE)) {
                NSWorkspace::sharedWorkspace().openURL(&url);
            }
        }

        #[unsafe(method(revealConfig:))]
        fn reveal_config(&self, _sender: Option<&AnyObject>) {
            menubar::reveal_config();
        }

        /// 메뉴 막대 아이콘을 숨긴 사람이 앱을 끝낼 길. Dock에 아이콘이 없어 다른 길이 없다.
        #[unsafe(method(quit:))]
        fn quit(&self, _sender: Option<&AnyObject>) {
            if std::env::var_os("RECENTIFY_TRACE").is_some() {
                eprintln!("quit from settings");
            }
            NSApplication::sharedApplication(self.mtm()).terminate(None);
        }
    }
);

define_class!(
    /// 위에서부터 쌓이는 뷰. 스크롤 목록의 내용이 상자 위쪽에 붙게 한다.
    #[unsafe(super(NSView))]
    #[thread_kind = MainThreadOnly]
    #[name = "RecentifyFlippedView"]
    struct Flipped;

    impl Flipped {
        #[unsafe(method(isFlipped))]
        fn is_flipped(&self) -> bool {
            true
        }
    }
);

fn target(mtm: MainThreadMarker) -> Retained<Target> {
    TARGET.with(|t| t.borrow_mut().get_or_insert_with(|| unsafe { msg_send![Target::alloc(mtm), init] }).clone())
}

/// 폴더 선택기로 `folder` 아래에서 제외할 하위 폴더를 고르게 하고 저장한다.
fn choose_excluded(mtm: MainThreadMarker, folder: &std::path::Path) {
    let panel = NSOpenPanel::openPanel(mtm);
    panel.setCanChooseDirectories(true);
    panel.setCanChooseFiles(false);
    panel.setAllowsMultipleSelection(true);
    panel.setDirectoryURL(Some(&NSURL::fileURLWithPath(&NSString::from_str(&folder.to_string_lossy()))));
    panel.setPrompt(Some(&NSString::from_str(tr("제외", "Exclude", "除外"))));
    panel.setMessage(Some(&NSString::from_str(tr(
        "목록에서 뺄 하위 폴더를 고릅니다. 그 아래의 파일도 모두 빠집니다.",
        "Choose subfolders to leave out of the list, along with everything under them.",
        "一覧から外すサブフォルダを選択します。中のファイルもすべて外れます。",
    ))));
    NSApplication::sharedApplication(mtm).activate();
    if panel.runModal() != NSModalResponseOK {
        return;
    }
    let chosen: Vec<PathBuf> =
        panel.URLs().iter().filter_map(|u| u.path()).map(|p| PathBuf::from(p.to_string())).collect();
    let relative: Vec<String> =
        chosen.iter().filter_map(|p| recentify_core::registry::relative_under(folder, p)).collect();
    if relative.len() < chosen.len() {
        // 이 폴더 자신이나 밖의 폴더를 골랐다.
        let alert = NSAlert::new(mtm);
        alert.setMessageText(&NSString::from_str(tr(
            "이 폴더 아래의 하위 폴더만 제외할 수 있습니다.",
            "Only subfolders of this folder can be excluded.",
            "このフォルダ内のサブフォルダのみ除外できます。",
        )));
        alert.setInformativeText(&NSString::from_str(&menubar::tilde(folder)));
        alert.runModal();
    }
    if relative.is_empty() {
        return;
    }
    menubar::apply(mtm, |c| {
        for rel in &relative {
            c.exclude(folder, rel);
        }
    });
}

fn path_for(tag: isize) -> Option<PathBuf> {
    UI.with(|u| u.borrow().as_ref().and_then(|ui| ui.paths.get(tag as usize).cloned()))
}

fn as_view(x: &impl AsRef<NSView>) -> Retained<NSView> {
    x.as_ref().retain()
}

fn label(mtm: MainThreadMarker, text: &str) -> Retained<NSTextField> {
    NSTextField::labelWithString(&NSString::from_str(text), mtm)
}

/// 컨트롤 아래에 두는 작은 설명 글.
fn note(mtm: MainThreadMarker, text: &str) -> Retained<NSTextField> {
    let l = NSTextField::wrappingLabelWithString(&NSString::from_str(text), mtm);
    l.setFont(Some(&NSFont::systemFontOfSize(NSFont::smallSystemFontSize())));
    l.setTextColor(Some(&NSColor::secondaryLabelColor()));
    l.setSelectable(false);
    l.setPreferredMaxLayoutWidth(LIST_W);
    l
}

fn button(mtm: MainThreadMarker, title: &str, action: objc2::runtime::Sel) -> Retained<NSButton> {
    let t = target(mtm);
    unsafe { NSButton::buttonWithTitle_target_action(&NSString::from_str(title), Some(&t), Some(action), mtm) }
}

fn checkbox(mtm: MainThreadMarker, title: &str, action: objc2::runtime::Sel) -> Retained<NSButton> {
    let t = target(mtm);
    unsafe { NSButton::checkboxWithTitle_target_action(&NSString::from_str(title), Some(&t), Some(action), mtm) }
}

fn stack(mtm: MainThreadMarker, vertical: bool, spacing: f64, views: &[Retained<NSView>]) -> Retained<NSStackView> {
    let s = NSStackView::stackViewWithViews(&NSArray::from_retained_slice(views), mtm);
    if vertical {
        s.setOrientation(NSUserInterfaceLayoutOrientation::Vertical);
        s.setAlignment(NSLayoutAttribute::Leading);
    } else {
        s.setOrientation(NSUserInterfaceLayoutOrientation::Horizontal);
        s.setAlignment(NSLayoutAttribute::FirstBaseline);
    }
    s.setSpacing(spacing);
    s
}

fn check(on: bool) -> isize {
    if on {
        NSControlStateValueOn
    } else {
        NSControlStateValueOff
    }
}

/// 설정 창을 연다. 이미 열려 있으면 앞으로 가져온다.
/// `activate`가 false면 포커스를 가져오지 않고 띄운다(화면 확인용).
pub fn show(mtm: MainThreadMarker, activate: bool) {
    if UI.with(|u| u.borrow().is_none()) {
        build(mtm);
    }
    refresh(mtm);
    let Some(window) = UI.with(|u| u.borrow().as_ref().map(|ui| ui.window.clone())) else { return };
    if activate {
        // Dock 아이콘이 없는 앱은 `activate()`만으로는 앞에 오지 않을 때가 있어(창이 뜨지만 글자 입력은 다른 앱으로 감)
        // 다른 앱보다 앞에 오도록 요청한다.
        #[allow(deprecated)]
        NSApplication::sharedApplication(mtm).activateIgnoringOtherApps(true);
        window.makeKeyAndOrderFront(None);
    } else {
        window.orderFrontRegardless();
    }
}

fn build(mtm: MainThreadMarker) {
    let t = target(mtm);
    let window = unsafe {
        NSWindow::initWithContentRect_styleMask_backing_defer(
            NSWindow::alloc(mtm),
            NSRect::new(NSPoint::new(0.0, 0.0), NSSize::new(520.0, 360.0)),
            NSWindowStyleMask::Titled | NSWindowStyleMask::Closable,
            NSBackingStoreType::Buffered,
            false,
        )
    };
    unsafe { window.setReleasedWhenClosed(false) };
    window.setTitle(&NSString::from_str(tr("Recentify 설정", "Recentify Settings", "Recentify 設定")));
    window.setDelegate(Some(ProtocolObject::from_ref(&*t)));

    let error = note(mtm, "");
    error.setTextColor(Some(&NSColor::systemOrangeColor()));

    // 단축키는 따로 뜨는 단축키 창에서 보고 바꾼다(팝업을 여는 키와 팝업 안에서 쓰는 키).
    let keys = button(mtm, tr("설정하기…", "Customize…", "設定する…"), sel!(openKeys:));
    let hotkey_note = note(mtm, "");

    // 추적 폴더: 높이가 정해진 목록 상자 안에 한 줄씩 쌓고, 넘치면 상자 안에서 스크롤한다.
    let folders = stack(mtm, true, 4.0, &[]);
    folders.setEdgeInsets(NSEdgeInsets { top: 8.0, left: 10.0, bottom: 8.0, right: 10.0 });
    folders.setTranslatesAutoresizingMaskIntoConstraints(false);
    let frame = NSRect::new(NSPoint::new(0.0, 0.0), NSSize::new(LIST_W, LIST_H));
    let document: Retained<Flipped> = unsafe { msg_send![Flipped::alloc(mtm), initWithFrame: frame] };
    document.setTranslatesAutoresizingMaskIntoConstraints(false);
    document.addSubview(&folders);
    folders.topAnchor().constraintEqualToAnchor(&document.topAnchor()).setActive(true);
    folders.leadingAnchor().constraintEqualToAnchor(&document.leadingAnchor()).setActive(true);
    folders.trailingAnchor().constraintEqualToAnchor(&document.trailingAnchor()).setActive(true);
    folders.bottomAnchor().constraintEqualToAnchor(&document.bottomAnchor()).setActive(true);
    let list = NSScrollView::initWithFrame(NSScrollView::alloc(mtm), frame);
    list.setHasVerticalScroller(true);
    list.setAutohidesScrollers(true);
    list.setBorderType(NSBorderType::BezelBorder);
    list.setDocumentView(Some(&document));
    let clip = list.contentView();
    document.topAnchor().constraintEqualToAnchor(&clip.topAnchor()).setActive(true);
    document.leadingAnchor().constraintEqualToAnchor(&clip.leadingAnchor()).setActive(true);
    document.trailingAnchor().constraintEqualToAnchor(&clip.trailingAnchor()).setActive(true);
    list.widthAnchor().constraintEqualToConstant(LIST_W).setActive(true);
    list.heightAnchor().constraintEqualToConstant(LIST_H).setActive(true);
    let add_folder = button(mtm, tr("폴더 추가…", "Add Folder…", "フォルダを追加…"), sel!(addFolder:));
    let folder_note = note(
        mtm,
        tr(
            "이 폴더들의 최근 파일이 팝업 목록에 나옵니다. 그룹을 나누면 팝업에서 ⌘1~⌘9로 그룹을 바꿔 봅니다.",
            "Recent files from these folders appear in the popup. Split them into groups to switch with ⌘1–⌘9 in the popup.",
            "これらのフォルダの最近のファイルがポップアップに表示されます。グループに分けると、ポップアップで ⌘1〜⌘9 で切り替えられます。",
        ),
    );
    let folder_cell = stack(mtm, true, 8.0, &[as_view(&list), as_view(&add_folder), as_view(&folder_note)]);
    // 항목 이름은 목록의 첫 줄 높이에 맞춘다.
    let folder_label =
        stack(mtm, true, 0.0, &[as_view(&label(mtm, tr("추적 폴더", "Watched folders", "監視フォルダ")))]);
    folder_label.setEdgeInsets(NSEdgeInsets { top: 9.0, left: 0.0, bottom: 0.0, right: 0.0 });

    let sort = NSPopUpButton::initWithFrame_pullsDown(
        NSPopUpButton::alloc(mtm),
        NSRect::new(NSPoint::new(0.0, 0.0), NSSize::new(200.0, 26.0)),
        false,
    );
    for title in [SortKey::Activity, SortKey::Added, SortKey::Modified].map(menubar::sort_title) {
        sort.addItemWithTitle(&NSString::from_str(title));
    }
    unsafe {
        sort.setTarget(Some(&t));
        sort.setAction(Some(sel!(setSort:)));
    }

    let icon = checkbox(
        mtm,
        tr("메뉴 막대에 아이콘 표시", "Show icon in the menu bar", "メニューバーにアイコンを表示"),
        sel!(toggleIcon:),
    );
    let icon_note = note(
        mtm,
        tr(
            "숨긴 뒤에는 팝업에서 ‘설정 열기’ 키(기본 ⌘,)로 이 창을 엽니다.",
            "When hidden, open this window from the popup with the Open Settings key (⌘, by default).",
            "非表示にした後は、ポップアップで「設定を開く」キー（デフォルトは ⌘,）を押すとこのウインドウが開きます。",
        ),
    );

    let login = checkbox(
        mtm,
        tr("로그인할 때 Recentify 시작", "Start Recentify at login", "ログイン時に Recentify を起動"),
        sel!(toggleLogin:),
    );

    // 언어: 고르면 바로 저장하고 이 창을 새 언어로 다시 만든다. 언어 이름은 그 언어로 적는다.
    let language = NSPopUpButton::initWithFrame_pullsDown(
        NSPopUpButton::alloc(mtm),
        NSRect::new(NSPoint::new(0.0, 0.0), NSSize::new(200.0, 26.0)),
        false,
    );
    for title in [tr("시스템 설정 따름", "System default", "システム設定に従う"), "English", "한국어", "日本語"]
    {
        language.addItemWithTitle(&NSString::from_str(title));
    }
    unsafe {
        language.setTarget(Some(&t));
        language.setAction(Some(sel!(setLanguage:)));
    }

    let access = label(mtm, "");
    let access_button =
        button(mtm, tr("시스템 설정 열기…", "Open System Settings…", "システム設定を開く…"), sel!(openAccessibility:));
    let access_cell = stack(mtm, true, 6.0, &[as_view(&access), as_view(&access_button)]);

    let reveal = button(mtm, tr("설정 파일 보기", "Show Settings File", "設定ファイルを表示"), sel!(revealConfig:));
    let version = label(mtm, &format!("Recentify {}", env!("CARGO_PKG_VERSION")));
    version.setTextColor(Some(&NSColor::secondaryLabelColor()));
    let quit = button(mtm, tr("Recentify 종료", "Quit Recentify", "Recentifyを終了"), sel!(quit:));
    let last = stack(mtm, false, 10.0, &[as_view(&reveal), as_view(&quit), as_view(&version)]);

    let empty = || objc2_app_kit::NSGridCell::emptyContentView(mtm);
    let rows: Vec<Retained<NSArray<NSView>>> = [
        [empty(), as_view(&error)],
        [as_view(&label(mtm, tr("단축키", "Hotkey", "ショートカット"))), as_view(&keys)],
        [empty(), as_view(&hotkey_note)],
        [as_view(&folder_label), as_view(&folder_cell)],
        [as_view(&label(mtm, tr("기본 정렬", "Default sort", "デフォルトの並び順"))), as_view(&sort)],
        [as_view(&label(mtm, tr("메뉴 막대", "Menu bar", "メニューバー"))), as_view(&icon)],
        [empty(), as_view(&icon_note)],
        [as_view(&label(mtm, tr("시작", "Startup", "起動"))), as_view(&login)],
        [as_view(&label(mtm, tr("언어", "Language", "言語"))), as_view(&language)],
        [as_view(&label(mtm, tr("권한", "Permission", "権限"))), as_view(&access_cell)],
        [empty(), as_view(&last)],
    ]
    .iter()
    .map(|r| NSArray::from_retained_slice(r))
    .collect();
    let grid = NSGridView::gridViewWithViews(&NSArray::from_retained_slice(&rows), mtm);
    grid.setRowSpacing(8.0);
    grid.setColumnSpacing(12.0);
    grid.setRowAlignment(NSGridRowAlignment::FirstBaseline);
    grid.columnAtIndex(0).setXPlacement(NSGridCellPlacement::Trailing);
    // 여러 줄짜리 칸(폴더, 권한)은 이름을 첫 줄 높이에 맞춘다.
    for row in [3, 9] {
        let r = grid.rowAtIndex(row);
        r.setRowAlignment(NSGridRowAlignment::None);
        r.setYPlacement(NSGridCellPlacement::Top);
    }
    // 설명 글은 바로 위 컨트롤에 붙이고, 항목 사이는 띄운다.
    for row in [3, 4, 5, 7, 8, 9, 10] {
        grid.rowAtIndex(row).setTopPadding(10.0);
    }
    grid.rowAtIndex(0).setHidden(true);

    let content =
        NSView::initWithFrame(NSView::alloc(mtm), NSRect::new(NSPoint::new(0.0, 0.0), NSSize::new(520.0, 360.0)));
    grid.setTranslatesAutoresizingMaskIntoConstraints(false);
    content.addSubview(&grid);
    grid.topAnchor().constraintEqualToAnchor_constant(&content.topAnchor(), MARGIN).setActive(true);
    grid.leadingAnchor().constraintEqualToAnchor_constant(&content.leadingAnchor(), MARGIN).setActive(true);
    content.trailingAnchor().constraintEqualToAnchor_constant(&grid.trailingAnchor(), MARGIN).setActive(true);
    content.bottomAnchor().constraintEqualToAnchor_constant(&grid.bottomAnchor(), MARGIN).setActive(true);
    window.setContentView(Some(&content));

    // 창에 온 키 입력을 먼저 본다: ⌘W.
    let block = RcBlock::new(move |event: NonNull<NSEvent>| -> *mut NSEvent {
        if on_key(unsafe { event.as_ref() }) {
            std::ptr::null_mut()
        } else {
            event.as_ptr()
        }
    });
    let monitor = unsafe { NSEvent::addLocalMonitorForEventsMatchingMask_handler(NSEventMask::KeyDown, &block) };

    UI.with(|u| {
        *u.borrow_mut() = Some(Ui {
            window: window.clone(),
            content,
            monitor,
            error,
            hotkey_note,
            keys,
            folders,
            add_folder,
            sort,
            icon,
            login,
            language,
            access,
            access_button,
            paths: Vec::new(),
        })
    });
    refresh(mtm);
    window.center();
}

/// 설정 파일과 지금 상태를 읽어 컨트롤에 반영하고 창 높이를 맞춘다.
fn refresh(mtm: MainThreadMarker) {
    let loaded = settings::load();
    let usable = loaded.error.is_none();
    UI.with(|u| {
        let mut u = u.borrow_mut();
        let Some(ui) = u.as_mut() else { return };

        ui.error.setStringValue(&NSString::from_str(loaded.error.as_deref().unwrap_or("")));
        if let Some(grid) = unsafe { ui.error.superview() }.and_then(|v| v.downcast::<NSGridView>().ok()) {
            grid.rowAtIndex(0).setHidden(usable);
        }

        let note = match (crate::hotkey::active().map(|h| h.label()), current()) {
            (Some(key), Lang::Ko) => {
                format!("지금 팝업을 여는 키는 {key}입니다. 팝업 안에서 쓰는 키도 함께 보고 바꿉니다.")
            }
            (Some(key), Lang::En) => {
                format!("The popup opens with {key}. The keys used inside the popup are there too.")
            }
            (Some(key), Lang::Ja) => {
                format!("ポップアップを開くキーは {key} です。ポップアップ内で使うキーもここで確認・変更できます。")
            }
            (None, lang) => recentify_core::lang::pick(
                lang,
                "팝업을 여는 키가 등록되어 있지 않습니다. 여기서 새 조합을 정합니다.",
                "No hotkey is registered for the popup. Set a new one here.",
                "ポップアップを開くキーが登録されていません。ここで新しい組み合わせを設定します。",
            )
            .to_string(),
        };
        ui.hotkey_note.setStringValue(&NSString::from_str(&note));
        ui.keys.setEnabled(usable);

        for v in ui.folders.arrangedSubviews().iter() {
            ui.folders.removeArrangedSubview(&v);
            v.removeFromSuperview();
        }
        ui.paths = loaded.config.folders.iter().map(|f| f.path.clone()).collect();
        if usable && loaded.config.folders.is_empty() {
            let none = label(mtm, tr("등록한 폴더가 없습니다", "No folders yet", "登録されたフォルダはありません"));
            none.setTextColor(Some(&NSColor::secondaryLabelColor()));
            ui.folders.addArrangedSubview(&none);
        }
        for (i, f) in loaded.config.folders.iter().enumerate() {
            let exists = f.path.is_dir();
            let shown = menubar::tilde(&f.path);
            let path = label(
                mtm,
                &if exists {
                    shown.clone()
                } else {
                    format!("{shown} · {}", tr("찾을 수 없음", "not found", "見つかりません"))
                },
            );
            path.setLineBreakMode(NSLineBreakMode::ByTruncatingMiddle);
            path.setToolTip(Some(&NSString::from_str(&shown)));
            if !exists {
                path.setTextColor(Some(&NSColor::secondaryLabelColor()));
            }
            // 경로가 남는 폭을 모두 쓰고, 모자라면 가운데를 줄인다.
            path.setContentHuggingPriority_forOrientation(1.0, NSLayoutConstraintOrientation::Horizontal);
            path.setContentCompressionResistancePriority_forOrientation(1.0, NSLayoutConstraintOrientation::Horizontal);
            let recursive =
                checkbox(mtm, tr("하위 폴더 포함", "Subfolders", "サブフォルダを含む"), sel!(toggleRecursive:));
            recursive.setState(check(f.recursive));
            // 폴더 그룹. 고르면 바로 저장한다.
            let group = NSPopUpButton::initWithFrame_pullsDown(
                NSPopUpButton::alloc(mtm),
                NSRect::new(NSPoint::new(0.0, 0.0), NSSize::new(84.0, 22.0)),
                false,
            );
            for n in 1..=recentify_core::config::MAX_GROUPS {
                group.addItemWithTitle(&NSString::from_str(&format!("{} {n}", tr("그룹", "Group", "グループ"))));
            }
            group.selectItemAtIndex(f.group as isize - 1);
            group.setTag(i as isize);
            group.setControlSize(NSControlSize::Small);
            group.setFont(Some(&NSFont::systemFontOfSize(NSFont::smallSystemFontSize())));
            group.setEnabled(usable);
            unsafe {
                group.setTarget(Some(&target(mtm)));
                group.setAction(Some(sel!(setFolderGroup:)));
            }
            // 제외한 하위 폴더. 누르면 메뉴가 열린다: 고르기, 그리고 지금 제외한 폴더(고르면 다시 포함).
            let exclude = NSPopUpButton::initWithFrame_pullsDown(
                NSPopUpButton::alloc(mtm),
                NSRect::new(NSPoint::new(0.0, 0.0), NSSize::new(70.0, 22.0)),
                true,
            );
            let word = tr("제외", "Exclude", "除外");
            exclude.addItemWithTitle(&NSString::from_str(&if f.exclude.is_empty() {
                word.to_string()
            } else {
                format!("{word} {}", f.exclude.len())
            }));
            if let Some(menu) = exclude.menu() {
                let entry = |title: &str, action, tag: isize| {
                    let it = unsafe {
                        NSMenuItem::initWithTitle_action_keyEquivalent(
                            NSMenuItem::alloc(mtm),
                            &NSString::from_str(title),
                            Some(action),
                            &NSString::new(),
                        )
                    };
                    unsafe { it.setTarget(Some(&target(mtm))) };
                    it.setTag(tag);
                    it
                };
                menu.addItem(&entry(
                    tr("제외할 폴더 고르기…", "Choose Folders to Exclude…", "除外するフォルダを選択…"),
                    sel!(excludeSubfolders:),
                    i as isize,
                ));
                if !f.exclude.is_empty() {
                    menu.addItem(&NSMenuItem::separatorItem(mtm));
                }
                for rel in &f.exclude {
                    let title = match current() {
                        Lang::Ko => format!("다시 포함: {rel}"),
                        Lang::En => format!("Include again: {rel}"),
                        Lang::Ja => format!("再び含める: {rel}"),
                    };
                    let item = entry(&title, sel!(includeSubfolder:), i as isize);
                    unsafe { item.setRepresentedObject(Some(&NSString::from_str(rel))) };
                    menu.addItem(&item);
                }
            }
            exclude.setControlSize(NSControlSize::Small);
            exclude.setFont(Some(&NSFont::systemFontOfSize(NSFont::smallSystemFontSize())));
            exclude.setEnabled(usable && f.recursive);
            let remove = button(mtm, tr("제거", "Remove", "登録解除"), sel!(removeFolder:));
            for b in [&recursive, &remove] {
                b.setTag(i as isize);
                b.setControlSize(NSControlSize::Small);
                b.setFont(Some(&NSFont::systemFontOfSize(NSFont::smallSystemFontSize())));
            }
            let row = stack(
                mtm,
                false,
                10.0,
                &[as_view(&path), as_view(&group), as_view(&recursive), as_view(&exclude), as_view(&remove)],
            );
            ui.folders.addArrangedSubview(&row);
            row.widthAnchor().constraintEqualToAnchor_constant(&ui.folders.widthAnchor(), -20.0).setActive(true);
        }
        ui.add_folder.setEnabled(usable);

        ui.sort.selectItemAtIndex(match loaded.config.sort {
            SortKey::Activity => 0,
            SortKey::Added => 1,
            SortKey::Modified => 2,
        });
        ui.sort.setEnabled(usable);
        ui.icon.setState(check(loaded.config.menu_bar_icon));
        ui.icon.setEnabled(usable);
        let login = crate::login::status();
        ui.login.setState(check(login == crate::login::Status::On));
        ui.login.setEnabled(login != crate::login::Status::Unavailable);
        ui.language.selectItemAtIndex(match loaded.config.language {
            Language::System => 0,
            Language::En => 1,
            Language::Ko => 2,
            Language::Ja => 3,
        });
        ui.language.setEnabled(usable);

        let trusted = crate::paste::can_post_keys();
        ui.access.setStringValue(&NSString::from_str(if trusted {
            tr(
                "손쉬운 사용 권한이 있습니다. 경로를 자동으로 넣을 수 있습니다.",
                "Accessibility is granted. Paths can be inserted for you.",
                "アクセシビリティの権限があります。パスを自動で挿入できます。",
            )
        } else {
            tr(
                "손쉬운 사용 권한이 없어 경로를 자동으로 넣지 못합니다. 복사는 됩니다.",
                "Accessibility is not granted, so paths cannot be inserted. Copying still works.",
                "アクセシビリティの権限がないため、パスを自動で挿入できません。コピーはできます。",
            )
        }));
        ui.access_button.setHidden(trusted);

        // 내용에 맞춰 높이를 바꾸되 창의 왼쪽 위는 그대로 둔다.
        ui.content.layoutSubtreeIfNeeded();
        let size = ui.content.fittingSize();
        let old = ui.window.frame();
        let new = ui.window.frameRectForContentRect(NSRect::new(NSPoint::new(0.0, 0.0), size));
        let origin = NSPoint::new(old.origin.x, old.origin.y + old.size.height - new.size.height);
        ui.window.setFrame_display(NSRect::new(origin, new.size), true);
    });
}

/// 누른 키가 새 단축키로 쓸 수 있는 조합인지. 쓸 수 없으면 사용자에게 보일 이유.
pub fn recorded(code: u16, cmd: bool, alt: bool, ctrl: bool, shift: bool) -> Result<Hotkey, &'static str> {
    let Some(key) = crate::hotkey::key_for_code(code) else {
        return Err(tr(
            "이 키는 단축키로 쓸 수 없습니다. 글자, 숫자, Space, Tab 가운데 하나를 누르세요.",
            "This key cannot be used. Press a letter, digit, Space or Tab.",
            "このキーはショートカットに使えません。文字、数字、Space、Tab のいずれかを押してください。",
        ));
    };
    if !(cmd || alt || ctrl) {
        return Err(tr(
            "⌘, ⌥, ⌃ 가운데 하나와 함께 누르세요.",
            "Hold ⌘, ⌥ or ⌃ as well.",
            "⌘、⌥、⌃ のいずれかと一緒に押してください。",
        ));
    }
    let hotkey = Hotkey { ctrl, alt, cmd, shift, key };
    if hotkey.is_reserved() {
        return Err(recentify_core::hotkey::reserved_note());
    }
    Ok(hotkey)
}

/// 설정 창에 온 키 입력. 처리했으면 true(창에는 전달하지 않는다). 메뉴가 없는 앱이라 ⌘W를 직접 처리한다.
fn on_key(event: &NSEvent) -> bool {
    let Some(window) = UI.with(|u| u.borrow().as_ref().map(|ui| ui.window.clone())) else { return false };
    if event.windowNumber() != window.windowNumber() {
        return false;
    }
    let flags = event.modifierFlags();
    let only_cmd = flags.contains(NSEventModifierFlags::Command)
        && !flags.contains(NSEventModifierFlags::Option)
        && !flags.contains(NSEventModifierFlags::Control);
    if only_cmd && event.keyCode() == 13 {
        window.performClose(None);
        return true;
    }
    false
}

/// 팝업을 부르는 새 조합을 등록하고 저장한다. 어느 쪽이든 실패하면 이전 조합으로 돌아가고 이유를 돌려준다.
pub fn bind_and_save(h: Hotkey) -> Result<(), String> {
    let old = crate::hotkey::active();
    if crate::hotkey::bind(h).is_err() {
        return Err(match current() {
            Lang::Ko => {
                format!(
                    "단축키({})를 등록하지 못했습니다. 다른 앱이 쓰고 있을 수 있습니다. 이전 조합을 유지합니다.",
                    h.label()
                )
            }
            Lang::En => format!(
                "Could not register {}. Another app may be using it. The previous combination is kept.",
                h.label()
            ),
            Lang::Ja => format!(
                "{} を登録できませんでした。ほかのアプリが使っている可能性があります。以前の組み合わせのままにします。",
                h.label()
            ),
        });
    }
    if let Err(message) = settings::edit(|c| c.hotkey = h) {
        if let Some(old) = old {
            let _ = crate::hotkey::bind(old);
        }
        return Err(message);
    }
    if std::env::var_os("RECENTIFY_TRACE").is_some() {
        eprintln!("hotkey bound={}", h.name());
    }
    Ok(())
}

/// 단축키를 등록하지 못했을 때의 안내 문구(제목, 설명).
pub fn bind_failure(h: Hotkey, e: crate::hotkey::BindError, lang: Lang) -> (String, String) {
    use crate::hotkey::BindError;
    let key = h.label();
    let title = match lang {
        Lang::Ko => format!("단축키({key})를 등록하지 못했습니다."),
        Lang::En => format!("Could not register the hotkey {key}."),
        Lang::Ja => format!("ショートカット {key} を登録できませんでした。"),
    };
    let detail = match (e, lang) {
        (BindError::NoKey, Lang::Ko) => "이 자판에는 없는 키입니다. 설정에서 다른 조합을 고르면 바로 쓸 수 있습니다.".to_string(),
        (BindError::NoKey, Lang::En) => {
            "This keyboard layout does not have that key. Choose another combination in Settings and it works right away."
                .to_string()
        }
        (BindError::NoKey, Lang::Ja) => {
            "このキーボード配列にはないキーです。設定で別の組み合わせを選ぶと、すぐに使えます。".to_string()
        }
        (BindError::Status(st), Lang::Ko) => format!(
            "다른 앱이 쓰고 있거나 이 macOS 버전에서 쓸 수 없는 조합일 수 있습니다(OSStatus {st}). 설정에서 다른 조합을 고르면 바로 쓸 수 있습니다."
        ),
        (BindError::Status(st), Lang::En) => format!(
            "Another app may be using it, or this version of macOS may not allow it (OSStatus {st}). Choose another combination in Settings and it works right away."
        ),
        (BindError::Status(st), Lang::Ja) => format!(
            "ほかのアプリが使っているか、この macOS のバージョンでは使えない組み合わせの可能性があります(OSStatus {st})。設定で別の組み合わせを選ぶと、すぐに使えます。"
        ),
    };
    (title, detail)
}

/// 시작할 때 단축키를 등록하지 못했다: 안내를 띄우고, 확인하면 설정 창을 연다.
pub fn report_bind_failure(mtm: MainThreadMarker, h: Hotkey, e: crate::hotkey::BindError) {
    let (title, detail) = bind_failure(h, e, current());
    let alert = NSAlert::new(mtm);
    alert.setMessageText(&NSString::from_str(&title));
    alert.setInformativeText(&NSString::from_str(&detail));
    alert.addButtonWithTitle(&NSString::from_str(tr("설정 열기", "Open Settings", "設定を開く")));
    NSApplication::sharedApplication(mtm).activate();
    alert.runModal();
    // 새 조합을 바로 정할 수 있게 단축키 창을 열고, 같은 사정을 그 창에도 적어 둔다.
    crate::keyswin::show(mtm, true);
    let next = tr(
        "맨 위 ‘팝업 열기’의 단추를 누른 뒤 새 조합을 누르세요.",
        "Click the button next to “Open the popup” at the top, then press a new combination.",
        "一番上の「ポップアップを開く」のボタンをクリックしてから、新しい組み合わせを押してください。",
    );
    crate::keyswin::set_note(&format!("{title} {next}"));
}

/// 확인용: 창의 내용을 PNG로 내보낸다. 창 테두리와 제목 막대는 들어가지 않는다.
pub fn snapshot(out: &str) -> bool {
    let Some(content) = UI.with(|u| u.borrow().as_ref().map(|ui| ui.content.clone())) else { return false };
    content.layoutSubtreeIfNeeded();
    let bounds = content.bounds();
    let Some(rep) = content.bitmapImageRepForCachingDisplayInRect(bounds) else { return false };
    content.cacheDisplayInRect_toBitmapImageRep(bounds, &rep);
    let png = unsafe {
        rep.representationUsingType_properties(
            objc2_app_kit::NSBitmapImageFileType::PNG,
            &objc2_foundation::NSDictionary::new(),
        )
    };
    png.is_some_and(|data| data.writeToFile_atomically(&NSString::from_str(out), true))
}

/// 언어를 바꾼 뒤 창을 새 언어로 다시 만든다. 창의 왼쪽 위는 그대로 둔다.
fn reopen(mtm: MainThreadMarker) {
    let Some(old) = UI.with(|u| u.borrow().as_ref().map(|ui| ui.window.clone())) else { return };
    let frame = old.frame();
    old.close();
    show(mtm, true);
    UI.with(|u| {
        if let Some(ui) = u.borrow().as_ref() {
            ui.window.setFrameTopLeftPoint(NSPoint::new(frame.origin.x, frame.origin.y + frame.size.height));
        }
    });
}

fn closed() {
    let Some(ui) = UI.with(|u| u.borrow_mut().take()) else { return };
    if let Some(monitor) = &ui.monitor {
        unsafe { NSEvent::removeMonitor(monitor) };
    }
    ui.window.setDelegate(None);
    // 닫기 처리가 끝나기 전에 창을 놓으면 안 되므로 다음 차례에 놓는다.
    CLOSING.with(|c| c.borrow_mut().push(ui));
    crate::after_ms(0, Box::new(|| CLOSING.with(|c| c.borrow_mut().clear())));
}

#[cfg(test)]
mod tests {
    use super::*;
    use recentify_core::hotkey::Key;

    #[test]
    fn recorded_combinations_follow_the_hotkey_rules() {
        // ⌘D
        assert_eq!(recorded(2, true, false, false, false).unwrap().name(), "cmd+d");
        // 모든 앱에서 종료, 창 닫기, 붙여넣기를 가로채는 조합은 받지 않는다(⌘Q, ⌘W, ⌘V). 보조 키가 더 붙으면 받는다.
        for code in [12, 13, 9] {
            assert_eq!(recorded(code, true, false, false, false), Err(recentify_core::hotkey::reserved_note()));
        }
        assert_eq!(recorded(9, true, false, false, true).unwrap().name(), "cmd+shift+v");
        // ⌃⌥Space
        let h = recorded(49, false, true, true, false).unwrap();
        assert_eq!((h.key, h.name().as_str()), (Key::Space, "ctrl+alt+space"));
        // 누른 조합은 설정 파일 표기로 저장했다가 그대로 다시 읽힌다.
        let h = recorded(32, true, false, false, true).unwrap();
        assert_eq!(Hotkey::parse(&h.name()), Ok(h));
        assert_eq!(h.name(), "cmd+shift+u");
        // 등록 실패 안내에는 조합과 할 일이 들어간다.
        let (title, detail) = bind_failure(Hotkey::default(), crate::hotkey::BindError::Status(-9878), Lang::Ko);
        assert_eq!(title, "단축키(⌥R)를 등록하지 못했습니다.");
        assert!(detail.contains("-9878") && detail.contains("설정에서 다른 조합"), "{detail}");
        let (title, detail) = bind_failure(Hotkey::default(), crate::hotkey::BindError::NoKey, Lang::En);
        assert_eq!(title, "Could not register the hotkey ⌥R.");
        assert!(detail.contains("keyboard layout") && detail.contains("Settings"), "{detail}");
        // ⌥R(기본값)
        assert_eq!(recorded(15, false, true, false, false).unwrap(), Hotkey::default());
        // 글자만, 또는 ⇧만 붙은 조합은 받지 않는다.
        assert!(recorded(2, false, false, false, false).is_err());
        assert!(recorded(2, false, false, false, true).is_err());
        // 단축키로 받지 않는 키(Return, 화살표).
        assert!(recorded(36, true, false, false, false).is_err());
        assert!(recorded(125, true, false, false, false).is_err());
        // 창 닫기와 종료는 막되, 다른 보조 키가 더 붙으면 받는다.
        assert!(recorded(13, true, false, false, false).is_err());
        assert!(recorded(12, true, false, false, false).is_err());
        assert!(recorded(13, true, true, false, false).is_ok());
    }
}
