//! 팝업. 호출할 때 만들고 닫을 때 해제한다.
//! 모델(MODEL)과 화면(UI)을 따로 보관해, AppKit이 데이터 소스를 다시 부르는 동안에도 빌림이 겹치지 않게 한다.

use crate::{draw, open, paste, thumb, timefmt};
use objc2::rc::Retained;
use objc2::runtime::{AnyClass, AnyObject, ProtocolObject, Sel};
use objc2::{define_class, msg_send, sel, MainThreadMarker, MainThreadOnly};
use objc2_app_kit::{
    NSAppearance, NSAppearanceCustomization, NSApplication, NSAutoresizingMaskOptions, NSBackingStoreType,
    NSBezierPath, NSColor, NSCompositingOperation, NSControl, NSControlTextEditingDelegate, NSEvent,
    NSEventModifierFlags, NSFont, NSFontWeightMedium, NSGlassEffectView, NSGraphicsContext, NSImage,
    NSImageSymbolConfiguration, NSImageView, NSLineBreakMode, NSPanel, NSResponder, NSScreen, NSScrollView,
    NSTableColumn, NSTableView, NSTableViewDataSource, NSTableViewDelegate, NSTextAlignment, NSTextField,
    NSTextFieldDelegate, NSTextView, NSView, NSVisualEffectBlendingMode, NSVisualEffectMaterial, NSVisualEffectState,
    NSVisualEffectView, NSWindow, NSWindowCollectionBehavior, NSWindowDelegate, NSWindowStyleMask, NSWorkspace,
};
use objc2_foundation::{
    NSIndexSet, NSInteger, NSNotification, NSObject, NSObjectProtocol, NSPoint, NSRect, NSSize, NSString,
};
use recentify_core::insertion::{insertion_text, InsertionError};
use recentify_core::keys::{Action, Chord, ChordKey, Keymap};
use recentify_core::labels::folder_labels;
use recentify_core::lang::{current, pick, tr, Lang};
use recentify_core::order::{self, SortKey};
use recentify_core::scan::ScanError;
use recentify_core::search::SearchIndex;
use recentify_core::{Entry, Nanos};
use std::cell::RefCell;
use std::collections::HashMap;

const WIDTH: f64 = 680.0;
/// 그룹 탭: 폴더 그룹이 둘 이상일 때 창 왼쪽 바깥으로 나오는 번호 탭.
/// 지금 그룹의 탭이 나온 길이, 다른 그룹의 탭이 나온 길이, 탭의 높이, 창 위쪽에서 탭 줄까지의 거리.
/// 탭은 검색 줄의 경계 아래에서 시작하고, 탭 하나가 목록의 한 행 옆에 가운데를 맞춰 놓인다.
/// 탭이 여섯 개를 넘으면 낮춰서 여섯 행 높이 안에 넣는다(`tab_pitch`).
const TAB_OUT: f64 = 26.0;
const TAB_IN: f64 = 20.0;
const TAB_H: f64 = 26.0;
const TAB_TOP: f64 = SEARCH_H + GAP;
const TAB_RADIUS: f64 = 8.0;
/// 가장 클 때의 창 가운데가 화면 위에서 얼마나 내려와 있는지(화면 높이에 대한 비율).
const CENTER_FROM_TOP: f64 = 0.45;
/// 목록 칸의 너비. 그 오른쪽은 미리 보기 칸이다.
const LIST_W: f64 = 400.0;
/// 화면 밖 스냅숏에서만 쓰는 모서리 반경. 실제 창의 모서리는 시스템이 정한다.
const RADIUS: f64 = 16.0;
/// 목록의 좌우 여백과 위아래 여백.
const PAD: f64 = 8.0;
const GAP: f64 = 6.0;
const ROW: f64 = 32.0;
/// 한 번에 보이는 행의 최대 개수. 결과가 이보다 적으면 창을 그만큼 줄인다.
const ROWS: usize = 8;
/// 결과가 있을 때 창이 줄어드는 한계. 미리 보기 칸에 그림과 글자가 들어갈 높이를 남긴다.
const MIN_ROWS: usize = 6;
const SEARCH_H: f64 = 46.0;
/// 검색 줄 맨 오른쪽의 설정 단추가 차지하는 폭.
const GEAR: f64 = 28.0;
/// 폴더 문제를 알리는 줄. 알릴 것이 있을 때만 검색 줄 아래에 생긴다.
const BANNER_H: f64 = 24.0;
const FOOT_H: f64 = 30.0;
/// 미리 보기 칸의 안쪽 여백과 그림 아래 글자 두 줄의 높이.
const PREVIEW_PAD: f64 = 16.0;
const PREVIEW_TEXT_H: f64 = 52.0;

/// 위에서부터 센 창의 배치. 결과가 없으면 미리 보기 칸 없이 한 행 자리에 빈 상태 문구를 둔다.
struct Layout {
    height: f64,
    list_top: f64,
    list_h: f64,
    preview: bool,
}

/// `tabs`는 그룹 탭의 수다. 결과가 없어도 탭이 창 옆에 다 들어가도록 그만큼의 행 높이를 둔다.
fn layout(results: usize, banner: bool, tabs: usize) -> Layout {
    let list_top = SEARCH_H + if banner { BANNER_H } else { 0.0 } + GAP;
    let rows = if results == 0 { tabs.clamp(1, MIN_ROWS) } else { results.clamp(MIN_ROWS, ROWS) };
    let list_h = ROW * rows as f64;
    Layout { height: list_top + list_h + GAP + FOOT_H, list_top, list_h, preview: results > 0 }
}

/// 미리 보기 칸에 지금 보이는 파일. 강조한 행이 바뀌면 새로 만든다.
struct Shown {
    path: String,
    size: Option<u64>,
    /// iCloud에만 있고 이 Mac에 내려받지 않은 파일. 다운로드를 시작하지 않으려고 썸네일을 요청하지 않는다.
    cloud_only: bool,
}

/// 팝업이 열려 있는 동안만 드는 썸네일. 강조한 행과 그 이웃 것을 미리 받아 두어, 행을 옮길 때 바로 보이게 한다.
#[derive(Default)]
struct Thumbs {
    /// 받은 결과(경로, 그림). 만들 수 없는 파일은 None이다. 오래된 것부터 버린다.
    done: Vec<(String, Option<Retained<NSImage>>)>,
    pending: Vec<(String, thumb::Request)>,
}

/// 들고 있는 썸네일의 최대 개수.
const THUMB_KEEP: usize = 6;
/// 강조한 행을 기준으로 썸네일을 받아 둘 행. 강조한 행이 먼저다.
const THUMB_AHEAD: [isize; 4] = [0, 1, -1, 2];

#[derive(Default)]
struct Model {
    /// 모든 그룹의 폴더. 그룹을 바꿀 때 다시 읽는 데 쓴다.
    all_folders: Vec<recentify_core::scan::Folder>,
    /// 폴더가 있는 그룹의 번호. 둘 이상일 때만 창 왼쪽에 번호 탭이 나온다.
    groups: Vec<u8>,
    /// 지금 보이는 그룹.
    group: u8,
    /// 팝업 안에서 쓰는 키(설정의 단축키 창에서 바꾼 것 포함).
    keys: Keymap,
    /// 지금 그룹에 속한 폴더의 경로(표시·삽입에 쓰는 표기).
    folders: Vec<String>,
    labels: Vec<String>,
    failures: Vec<(usize, ScanError)>,
    /// 하위 폴더가 한도를 넘어 일부만 읽은 폴더.
    truncated: Vec<usize>,
    /// 한도를 넘어 색인을 채우는 중인 폴더. 지금은 얕은 폴더의 파일만 있다.
    filling: Vec<usize>,
    /// 설정 파일을 읽지 못한 이유.
    notice: Option<String>,
    entries: Vec<Entry>,
    index: Option<SearchIndex>,
    /// 검색어와 일치하는 항목의 위치(정렬 순서 유지).
    view: Vec<usize>,
    /// 강조한 행(view 안에서의 위치).
    hl: usize,
    /// 표시한 파일의 경로. 표시한 순서를 지킨다.
    marks: Vec<String>,
    query: String,
    key: SortKey,
    now: Nanos,
    /// 호출한 앱.
    target_pid: i32,
    /// 넣지 못한 이유처럼 잠깐 알리는 문구. 다음 조작에서 지운다.
    message: Option<String>,
    /// ⌘를 누르고 있다. 하단 안내가 나머지 동작의 키로 바뀐다.
    more: bool,
}

struct Ui {
    panel: Retained<Panel>,
    chrome: Retained<Chrome>,
    scroll: Retained<NSScrollView>,
    table: Retained<ListTable>,
    field: Retained<NSTextField>,
    /// 그룹 탭. 그룹이 하나뿐이면 없다.
    tabs: Option<TabStrip>,
    _controller: Retained<Controller>,
}

/// 창 왼쪽에 붙는 그룹 탭: 따로 뜨는 작은 창, 탭마다의 바탕(시스템 반투명 재질), 번호를 그리는 뷰.
struct TabStrip {
    window: Retained<NSPanel>,
    glass: Vec<Retained<NSView>>,
    overlay: Retained<Tabs>,
}

thread_local! {
    static MODEL: RefCell<Model> = RefCell::new(Model::default());
    static UI: RefCell<Option<Ui>> = const { RefCell::new(None) };
    /// 화면 밖에서 그림으로 뽑는 중. 유리는 화면 밖에서 그려지지 않아 단색 바탕으로 대신한다.
    static OFFSCREEN: std::cell::Cell<bool> = const { std::cell::Cell::new(false) };
    static SHOWN: RefCell<Option<Shown>> = const { RefCell::new(None) };
    static THUMBS: RefCell<Thumbs> = RefCell::new(Thumbs::default());
    /// 확장자별 종류 아이콘. 파일을 열지 않고 확장자만으로 얻는다. 팝업을 닫으면 비운다.
    static ICONS: RefCell<HashMap<String, Retained<NSImage>>> = RefCell::new(HashMap::new());
}

// ---- AppKit 클래스

define_class!(
    /// 테두리 없는 패널은 기본으로 키 창이 될 수 없어 재정의한다. 메뉴가 없으므로 ⌘ 단축키도 여기서 받는다.
    #[unsafe(super(NSPanel, NSWindow, NSResponder, NSObject))]
    #[thread_kind = MainThreadOnly]
    #[name = "RecentifyPanel"]
    struct Panel;

    impl Panel {
        #[unsafe(method(canBecomeKeyWindow))]
        fn can_become_key(&self) -> bool {
            true
        }

        #[unsafe(method(performKeyEquivalent:))]
        fn key_equivalent(&self, event: &NSEvent) -> bool {
            handle_key_equivalent(self.mtm(), event)
        }

        /// ⌘를 누르고 있는 동안 하단 안내를 나머지 동작의 키로 바꾼다.
        #[unsafe(method(flagsChanged:))]
        fn flags_changed(&self, event: &NSEvent) {
            show_more(event.modifierFlags().contains(NSEventModifierFlags::Command));
        }
    }
);

define_class!(
    /// 행을 직접 그리는 표. 셀은 쓰지 않는다. 검색 필드가 포커스를 가진 채로도 강조한 행이 그대로 보인다.
    #[unsafe(super(NSTableView, NSControl, NSView, NSResponder, NSObject))]
    #[thread_kind = MainThreadOnly]
    #[name = "RecentifyListTable"]
    struct ListTable;

    impl ListTable {
        #[unsafe(method(drawRow:clipRect:))]
        fn draw_row(&self, row: NSInteger, _clip: NSRect) {
            draw_row(self.rectOfRow(row), row as usize);
        }
    }
);

define_class!(
    /// 팝업의 바탕 위에 검색 줄의 알약, 알림 줄, 빈 상태 문구, 하단 줄을 그린다. 좌표는 위에서 아래로 센다.
    #[unsafe(super(NSView, NSResponder, NSObject))]
    #[thread_kind = MainThreadOnly]
    #[name = "RecentifyChrome"]
    struct Chrome;

    impl Chrome {
        #[unsafe(method(isFlipped))]
        fn is_flipped(&self) -> bool {
            true
        }

        #[unsafe(method(drawRect:))]
        fn draw_rect(&self, _dirty: NSRect) {
            draw_chrome(self.bounds());
        }
    }
);

define_class!(
    /// 그룹 탭의 번호를 그리고 누름을 받는다. 좌표는 위에서 아래로 센다.
    #[unsafe(super(NSView, NSResponder, NSObject))]
    #[thread_kind = MainThreadOnly]
    #[name = "RecentifyTabs"]
    struct Tabs;

    impl Tabs {
        #[unsafe(method(isFlipped))]
        fn is_flipped(&self) -> bool {
            true
        }

        #[unsafe(method(drawRect:))]
        fn draw_rect(&self, _dirty: NSRect) {
            draw_tabs();
        }

        // 탭 창은 키 창이 아니다. 첫 누름을 바로 받는다.
        #[unsafe(method(acceptsFirstMouse:))]
        fn accepts_first_mouse(&self, _event: Option<&NSEvent>) -> bool {
            true
        }

        #[unsafe(method(mouseDown:))]
        fn mouse_down(&self, event: &NSEvent) {
            let p = self.convertPoint_fromView(event.locationInWindow(), None);
            let hit = MODEL.with(|m| {
                let m = m.borrow();
                m.groups.iter().enumerate().find_map(|(n, g)| {
                    let r = tab_rect(n, *g == m.group, m.groups.len());
                    let inside = p.x >= r.origin.x && p.y >= r.origin.y && p.y < r.origin.y + r.size.height;
                    inside.then_some(*g)
                })
            });
            if let Some(group) = hit {
                switch_group(group);
            }
        }
    }
);

define_class!(
    #[unsafe(super(NSObject))]
    #[thread_kind = MainThreadOnly]
    #[name = "RecentifyController"]
    struct Controller;

    unsafe impl NSObjectProtocol for Controller {}

    unsafe impl NSTableViewDataSource for Controller {
        #[unsafe(method(numberOfRowsInTableView:))]
        fn rows(&self, _tv: &NSTableView) -> NSInteger {
            MODEL.with(|m| m.borrow().view.len() as NSInteger)
        }

        #[unsafe(method_id(tableView:objectValueForTableColumn:row:))]
        fn value(&self, _tv: &NSTableView, _c: Option<&NSTableColumn>, _row: NSInteger) -> Option<Retained<AnyObject>> {
            None // 행은 ListTable이 직접 그린다.
        }
    }

    unsafe impl NSControlTextEditingDelegate for Controller {
        #[unsafe(method(controlTextDidChange:))]
        fn text_changed(&self, _n: &NSNotification) {
            let q = UI.with(|u| u.borrow().as_ref().map(|u| u.field.stringValue().to_string())).unwrap_or_default();
            if std::env::var_os("RECENTIFY_TRACE").is_some() {
                eprintln!("query_chars={}", q.chars().count()); // 내용은 남기지 않는다.
            }
            MODEL.with(|m| {
                let mut m = m.borrow_mut();
                m.query = q;
                refilter(&mut m);
            });
            refresh();
        }

        #[unsafe(method(control:textView:doCommandBySelector:))]
        fn command(&self, _c: &NSTextField, _tv: &NSTextView, s: Sel) -> bool {
            handle_command(s)
        }
    }

    unsafe impl NSTextFieldDelegate for Controller {}

    impl Controller {
        /// 검색 줄의 설정 단추. ⌘,와 같다.
        #[unsafe(method(openSettings:))]
        fn open_settings(&self, _sender: Option<&AnyObject>) {
            open_settings(self.mtm());
        }

        /// 행을 두 번 누르면 Return과 같다. 첫 번째 누름에서 그 행이 이미 강조돼 있다.
        #[unsafe(method(rowDoubleClicked:))]
        fn row_double_clicked(&self, _sender: Option<&AnyObject>) {
            let on_row = UI.with(|u| u.borrow().as_ref().is_some_and(|u| u.table.clickedRow() >= 0));
            if on_row {
                follow_clicked_row();
                accept(Act::Insert);
            }
        }
    }

    unsafe impl NSTableViewDelegate for Controller {
        #[unsafe(method(tableViewSelectionDidChange:))]
        fn selection_changed(&self, _n: &NSNotification) {
            follow_clicked_row();
        }
    }

    unsafe impl NSWindowDelegate for Controller {
        #[unsafe(method(windowDidResignKey:))]
        fn resigned(&self, _n: &NSNotification) {
            close();
        }
    }
);

/// 메뉴가 없는 앱이라 ⌘ 단축키를 직접 처리한다. 처리했으면 true.
fn handle_key_equivalent(mtm: MainThreadMarker, event: &NSEvent) -> bool {
    let flags = event.modifierFlags();
    if !flags.contains(NSEventModifierFlags::Command) {
        return false;
    }
    let chars = event.characters().map(|s| s.to_string()).unwrap_or_default();
    let shift = flags.contains(NSEventModifierFlags::Shift);
    let key = chord_key(&chars, event.keyCode(), shift);
    if std::env::var_os("RECENTIFY_TRACE").is_some() {
        eprintln!("keyeq code={} chars={chars:?} key={key:?}", event.keyCode());
    }
    let Some(key) = key else { return false };
    let chord = Chord {
        cmd: true,
        shift,
        alt: flags.contains(NSEventModifierFlags::Option),
        ctrl: flags.contains(NSEventModifierFlags::Control),
        key,
    };
    // 바꿀 수 없는 조합: 그룹 바꾸기와 검색어 편집.
    if chord == Chord::cmd(key) {
        match key {
            ChordKey::Char(c @ '1'..='9') => {
                switch_group(c as u8 - b'0');
                return true;
            }
            ChordKey::Char('v') => {
                edit_action(mtm, sel!(paste:));
                return true;
            }
            ChordKey::Char('x') => {
                edit_action(mtm, sel!(cut:));
                return true;
            }
            ChordKey::Char('a') => {
                edit_action(mtm, sel!(selectAll:));
                return true;
            }
            _ => {}
        }
    }
    let action = MODEL.with(|m| m.borrow().keys.action_for(&chord));
    match action {
        Some(action) => {
            run_action(mtm, action);
            true
        }
        None => false,
    }
}

/// 조합이 맡은 동작을 한다. 조합은 설정의 단축키 창에서 바꾼다.
fn run_action(mtm: MainThreadMarker, action: Action) {
    match action {
        Action::Insert => accept(Act::Insert),
        Action::Mark => toggle_mark(1),
        Action::MarkUp => toggle_mark(-1),
        Action::Open => open_selected(),
        Action::Reveal => reveal_selected(),
        // 파일로 복사와, 경로 글자만 복사.
        Action::CopyFile => accept(Act::CopyFiles),
        Action::CopyPath => accept(Act::CopyPath),
        Action::Sort => cycle_sort(),
        Action::Settings => open_settings(mtm),
    }
}

/// 팝업을 닫고 설정 창을 연다(⌘,와 검색 줄의 설정 단추).
fn open_settings(mtm: MainThreadMarker) {
    if std::env::var_os("RECENTIFY_TRACE").is_some() {
        eprintln!("open settings");
    }
    close();
    crate::prefs::show(mtm, true);
}

/// 누른 키가 조합의 어느 키인지. Return과 Tab은 키 자리로 안다.
/// 글자는 ⌘를 누른 채의 글자를 따른다(한글 입력에서도 로마자이고, 다른 배열에서는 그 배열의 글자다).
/// 로마자가 아니거나(입력 소스에 따라 ㅍ 같은 자모가 온다) ⇧로 바뀐 문장 부호면 키 자리(ANSI 배열)로 정한다.
pub(crate) fn chord_key(chars: &str, key_code: u16, shift: bool) -> Option<ChordKey> {
    match key_code {
        36 | 76 => return Some(ChordKey::Return), // Return, 숫자판 Enter
        48 => return Some(ChordKey::Tab),
        _ => {}
    }
    match chars.chars().next().map(|c| c.to_ascii_lowercase()) {
        Some(c) if c.is_ascii_alphabetic() => Some(ChordKey::Char(c)),
        Some(c) if !shift && (c.is_ascii_digit() || recentify_core::keys::PUNCTUATION.contains(c)) => {
            Some(ChordKey::Char(c))
        }
        _ => ansi_char(key_code).map(ChordKey::Char),
    }
}

/// ANSI 배열에서 그 자리의 글자, 숫자, 문장 부호.
fn ansi_char(key_code: u16) -> Option<char> {
    const KEYS: [(u16, char); 47] = [
        (0, 'a'),
        (1, 's'),
        (2, 'd'),
        (3, 'f'),
        (4, 'h'),
        (5, 'g'),
        (6, 'z'),
        (7, 'x'),
        (8, 'c'),
        (9, 'v'),
        (11, 'b'),
        (12, 'q'),
        (13, 'w'),
        (14, 'e'),
        (15, 'r'),
        (16, 'y'),
        (17, 't'),
        (18, '1'),
        (19, '2'),
        (20, '3'),
        (21, '4'),
        (22, '6'),
        (23, '5'),
        (24, '='),
        (25, '9'),
        (26, '7'),
        (27, '-'),
        (28, '8'),
        (29, '0'),
        (30, ']'),
        (31, 'o'),
        (32, 'u'),
        (33, '['),
        (34, 'i'),
        (35, 'p'),
        (37, 'l'),
        (38, 'j'),
        (39, '\''),
        (40, 'k'),
        (41, ';'),
        (42, '\\'),
        (43, ','),
        (44, '/'),
        (45, 'n'),
        (46, 'm'),
        (47, '.'),
        (50, '`'),
    ];
    KEYS.iter().find(|(code, _)| *code == key_code).map(|(_, c)| *c)
}

/// 검색 필드의 편집 명령을 팝업 동작으로 바꾼다. 처리했으면 true.
fn handle_command(s: Sel) -> bool {
    if s == sel!(moveUp:) {
        move_highlight(-1);
    } else if s == sel!(moveDown:) {
        move_highlight(1);
    } else if s == sel!(cancelOperation:) {
        close();
    } else if s == sel!(insertNewline:) {
        // ⇧Return도 이 명령으로 온다. ⇧는 지금 처리 중인 키 입력에서 읽는다.
        let shift = MainThreadMarker::new()
            .and_then(|mtm| NSApplication::sharedApplication(mtm).currentEvent())
            .is_some_and(|e| e.modifierFlags().contains(NSEventModifierFlags::Shift));
        run_plain(ChordKey::Return, shift);
    } else if s == sel!(insertTab:) {
        run_plain(ChordKey::Tab, false);
    } else if s == sel!(insertBacktab:) {
        run_plain(ChordKey::Tab, true);
    } else {
        return false;
    }
    true
}

/// ⌘ 없이 누른 Return이나 Tab이 맡은 동작을 한다. 맡은 동작이 없으면 아무 일도 하지 않는다
/// (검색 필드가 줄을 바꾸거나 포커스를 옮기지 않게 한다).
fn run_plain(key: ChordKey, shift: bool) {
    let chord = Chord { shift, ..Chord::plain(key) };
    let action = MODEL.with(|m| m.borrow().keys.action_for(&chord));
    if let (Some(action), Some(mtm)) = (action, MainThreadMarker::new()) {
        run_action(mtm, action);
    }
}

fn edit_action(mtm: MainThreadMarker, action: Sel) {
    let app = NSApplication::sharedApplication(mtm);
    unsafe { app.sendAction_to_from(action, None, None) };
}

// ---- 모델

/// 그룹 탭의 수. 그룹이 하나뿐이면 탭이 없다.
fn tab_count(m: &Model) -> usize {
    if m.groups.len() > 1 {
        m.groups.len()
    } else {
        0
    }
}

/// 탭 하나가 차지하는 세로 칸. 여섯 개까지는 목록의 한 행과 같고, 더 많으면 여섯 행 높이를 나눠 쓴다.
fn tab_pitch(count: usize) -> f64 {
    if count <= MIN_ROWS {
        ROW
    } else {
        ROW * MIN_ROWS as f64 / count as f64
    }
}

/// 탭 `count`개가 차지하는 높이.
fn tabs_height(count: usize) -> f64 {
    count as f64 * tab_pitch(count)
}

/// n번째 탭의 자리(탭 창 안, 위에서 아래로 센 좌표). 지금 그룹의 탭이 더 길게 나온다.
/// 오른쪽은 탭 창 밖으로 넘겨, 본 창에 닿는 쪽의 둥근 모서리가 잘리게 한다.
fn tab_rect(n: usize, on: bool, count: usize) -> NSRect {
    let out = if on { TAB_OUT } else { TAB_IN };
    let pitch = tab_pitch(count);
    // 칸이 좁아지면 탭도 낮추되 탭 사이에 3 pt는 남긴다.
    let h = TAB_H.min(pitch - 3.0);
    NSRect::new(
        NSPoint::new(TAB_OUT - out, n as f64 * pitch + (pitch - h) / 2.0),
        NSSize::new(out + TAB_RADIUS * 2.0, h),
    )
}

/// 탭의 번호. 그림으로 내보낼 때는 바탕도 여기서 칠한다.
fn draw_tabs() {
    let (groups, group) = MODEL.with(|m| {
        let m = m.borrow();
        (m.groups.clone(), m.group)
    });
    let flat = OFFSCREEN.with(|o| o.get());
    for (n, g) in groups.iter().enumerate() {
        let on = *g == group;
        let r = tab_rect(n, on, groups.len());
        if flat {
            draw::fill(&draw::rounded(r, TAB_RADIUS), &NSColor::windowBackgroundColor());
        }
        // 지금 그룹의 탭은 강조색으로 채운다. 길이와 글자 밝기만으로는 어느 탭이 켜졌는지 잘 보이지 않았다.
        // 파일에 붙는 순번 표시와 같은 색, 같은 흰 숫자다.
        if on {
            draw::fill(&draw::rounded(r, TAB_RADIUS), &NSColor::controlAccentColor());
        }
        let (font, color) = if on {
            (draw::semibold(12.5), NSColor::whiteColor())
        } else {
            (draw::medium(11.5), NSColor::secondaryLabelColor())
        };
        let number = draw::text(&g.to_string(), &font, &color);
        let x = r.origin.x + 3.0;
        draw::line(
            &number,
            x,
            r.origin.y + r.size.height / 2.0,
            TAB_OUT - x,
            NSLineBreakMode::ByClipping,
            NSTextAlignment::Center,
        );
    }
}

/// 탭 창을 본 창의 왼쪽 위에 붙이고, 지금 그룹에 맞춰 탭의 길이를 바꾼다.
fn place_tabs(u: &Ui) {
    let Some(t) = &u.tabs else { return };
    let (groups, group) = MODEL.with(|m| {
        let m = m.borrow();
        (m.groups.clone(), m.group)
    });
    let height = tabs_height(groups.len());
    let frame = u.panel.frame();
    let top = frame.origin.y + frame.size.height - TAB_TOP;
    let rect = NSRect::new(NSPoint::new(frame.origin.x - TAB_OUT, top - height), NSSize::new(TAB_OUT, height));
    for (n, (g, glass)) in groups.iter().zip(&t.glass).enumerate() {
        let r = tab_rect(n, *g == group, groups.len());
        // 바탕은 아래에서 위로 세는 좌표에 놓인다.
        glass.setFrame(NSRect::new(NSPoint::new(r.origin.x, height - r.origin.y - r.size.height), r.size));
    }
    t.window.setFrame_display(rect, true);
    NSView::setNeedsDisplay(&t.overlay, true);
    t.window.invalidateShadow();
}

/// 그룹 탭을 만든다. 본 창의 자식 창이라 본 창과 함께 뜨고 사라진다.
fn build_tabs(mtm: MainThreadMarker, panel: &Panel, count: usize) -> TabStrip {
    let rect = NSRect::new(NSPoint::new(0.0, 0.0), NSSize::new(TAB_OUT, tabs_height(count)));
    // 테두리 없는 패널은 키 창이 되지 않는다. 눌러도 검색 필드가 입력을 계속 받고, 다른 앱의 포커스도 가져오지 않는다.
    let window: Retained<NSPanel> = unsafe {
        msg_send![NSPanel::alloc(mtm), initWithContentRect: rect, styleMask: NSWindowStyleMask::NonactivatingPanel, backing: NSBackingStoreType::Buffered, defer: false]
    };
    unsafe { window.setReleasedWhenClosed(false) };
    window.setLevel(3);
    window.setOpaque(false);
    window.setBackgroundColor(Some(&NSColor::clearColor()));
    window.setHasShadow(true);
    window.setAnimationBehavior(objc2_app_kit::NSWindowAnimationBehavior::None);
    window.setCollectionBehavior(
        NSWindowCollectionBehavior::CanJoinAllSpaces | NSWindowCollectionBehavior::FullScreenAuxiliary,
    );
    let content = NSView::initWithFrame(NSView::alloc(mtm), rect);
    // 탭의 바탕은 시스템의 반투명 재질이다. 유리(NSGlassEffectView)는 이렇게 작으면 뒤가 밝을 때
    // 스스로 밝아져 본 창과 어긋난다(실제 화면에서 확인). 모서리는 늘어나는 마스크 그림으로 깎는다.
    let mask = {
        let side = TAB_RADIUS * 2.0 + 1.0;
        let paint = block2::RcBlock::new(|r: NSRect| -> objc2::runtime::Bool {
            draw::fill(&draw::rounded(r, TAB_RADIUS), &NSColor::blackColor());
            true.into()
        });
        let image = NSImage::imageWithSize_flipped_drawingHandler(NSSize::new(side, side), false, &paint);
        image.setCapInsets(objc2_foundation::NSEdgeInsets {
            top: TAB_RADIUS,
            left: TAB_RADIUS,
            bottom: TAB_RADIUS,
            right: TAB_RADIUS,
        });
        image.setResizingMode(objc2_app_kit::NSImageResizingMode::Stretch);
        image
    };
    let mut glass: Vec<Retained<NSView>> = Vec::new();
    for _ in 0..count {
        let effect = NSVisualEffectView::new(mtm);
        effect.setMaterial(NSVisualEffectMaterial::Popover);
        effect.setBlendingMode(NSVisualEffectBlendingMode::BehindWindow);
        effect.setState(NSVisualEffectState::Active);
        effect.setMaskImage(Some(&mask));
        content.addSubview(&effect);
        glass.push(Retained::into_super(effect));
    }
    let overlay: Retained<Tabs> = unsafe { msg_send![Tabs::alloc(mtm), initWithFrame: rect] };
    overlay.setAutoresizingMask(
        NSAutoresizingMaskOptions::ViewWidthSizable | NSAutoresizingMaskOptions::ViewHeightSizable,
    );
    content.addSubview(&overlay);
    window.setContentView(Some(&content));
    unsafe { panel.addChildWindow_ordered(&window, objc2_app_kit::NSWindowOrderingMode::Below) };
    TabStrip { window, glass, overlay }
}

/// 지금 그룹의 폴더를 읽어 목록을 채운다. 팝업을 열 때와 그룹을 바꿀 때 쓴다.
fn fill(m: &mut Model) {
    let folders: Vec<recentify_core::scan::Folder> =
        m.all_folders.iter().filter(|f| f.group == m.group).cloned().collect();
    let collected = recentify_core::collect_folders_with(
        &folders,
        m.key,
        m.now,
        recentify_core::TreeLimits::default(),
        &mut crate::indexer::snapshot,
    );
    // 한도를 넘은 폴더는 색인을 채우기 시작한다. 다음 호출부터는 색인에서 전체를 보여 준다.
    let (filling, truncated): (Vec<usize>, Vec<usize>) =
        collected.truncated.iter().partition(|&&i| crate::indexer::ensure(&folders[i]));
    let folder_strings: Vec<String> = folders.iter().map(|f| f.path.to_string_lossy().into_owned()).collect();
    m.labels = folder_labels(&folder_strings);
    m.folders = folder_strings;
    m.failures = collected.failures;
    m.truncated = truncated;
    m.filling = filling;
    m.entries = collected.entries;
    rebuild_index(m);
}

/// ⌘1~⌘9: 그 그룹으로 바꾸고, 다음 호출도 그 그룹으로 열도록 저장한다. 검색어와 표시는 유지한다.
fn switch_group(group: u8) {
    let changed = MODEL.with(|m| {
        let mut m = m.borrow_mut();
        if m.group == group || !m.groups.contains(&group) {
            return false;
        }
        m.group = group;
        fill(&mut m);
        if std::env::var_os("RECENTIFY_TRACE").is_some() {
            eprintln!("group={group} files={}", m.entries.len());
        }
        true
    });
    if !changed {
        return;
    }
    // 저장하지 못해도(테스트용 폴더로 실행 중일 때 등) 이번 팝업에서는 바꾼 그룹을 보여 준다.
    let _ = crate::settings::edit(|c| c.active_group = group);
    refresh();
}

fn refilter(m: &mut Model) {
    // 검색 키는 처음 검색할 때 만든다. 대부분의 호출은 검색 없이 맨 위의 파일을 고르고 끝나는데,
    // 열 때마다 파일 수만큼 키를 만들면 그만큼 느려지고 잠깐 쓴 메모리가 남는다.
    m.view = if recentify_core::search::fold(&m.query).is_empty() {
        (0..m.entries.len()).collect()
    } else {
        let entries = &m.entries;
        m.index.get_or_insert_with(|| SearchIndex::new(entries.iter().map(|e| e.name.as_str()))).matches(&m.query)
    };
    m.hl = 0;
}

/// 목록의 내용이나 순서가 바뀌었다. 검색 키는 버리고, 검색어가 있으면 다시 만든다.
fn rebuild_index(m: &mut Model) {
    m.index = None;
    refilter(m);
}

fn cell_text(m: &Model, column: &str, row: usize) -> String {
    let Some(e) = m.view.get(row).and_then(|&i| m.entries.get(i)) else { return String::new() };
    match column {
        "folder" => match (m.labels.get(e.folder), m.folders.get(e.folder)) {
            (Some(label), Some(folder)) => recentify_core::labels::location(label, folder, &e.path),
            _ => String::new(),
        },
        "time" => {
            let (t, source) = match m.key {
                SortKey::Activity => match e.activity() {
                    Some((t, s)) => (Some(t), Some(s)),
                    None => (None, None),
                },
                k => (k.time(e), None),
            };
            let base = timefmt::format(t, m.now);
            timefmt::with_source(&base, source)
        }
        _ => String::new(),
    }
}

fn extension(name: &str) -> String {
    match name.rsplit_once('.') {
        Some((stem, ext)) if !stem.is_empty() => ext.to_lowercase(),
        _ => String::new(),
    }
}

/// 확장자에 해당하는 시스템 종류 아이콘. 파일 고유 아이콘이나 썸네일은 만들지 않는다.
fn icon_for(ext: &str) -> Retained<NSImage> {
    ICONS.with(|c| {
        c.borrow_mut()
            .entry(ext.to_string())
            .or_insert_with(|| {
                let ws = NSWorkspace::sharedWorkspace();
                let img: Retained<NSImage> = unsafe { msg_send![&*ws, iconForFileType: &*NSString::from_str(ext)] };
                img.setSize(NSSize::new(ICON, ICON));
                img
            })
            .clone()
    })
}

fn sort_label(k: SortKey) -> &'static str {
    match k {
        SortKey::Activity => tr("최근 활동", "Recent activity", "最近のアクティビティ"),
        SortKey::Added => tr("추가된 날짜", "Date added", "追加日"),
        SortKey::Modified => tr("수정 시각", "Date modified", "変更日"),
    }
}

/// 폴더와 설정의 문제. 있으면 검색 줄 아래에 한 줄로 알린다.
fn banner_text(m: &Model) -> String {
    if let Some(notice) = &m.notice {
        return notice.clone();
    }
    if m.folders.is_empty() {
        let key = m.keys.get(Action::Settings).label();
        return match current() {
            Lang::Ko => format!("추적 폴더가 없습니다. 설정({key})에서 추가합니다."),
            Lang::En => format!("No watched folders. Add one in Settings ({key})."),
            Lang::Ja => format!("監視フォルダがありません。設定（{key}）で追加します。"),
        };
    }
    let mut parts: Vec<String> = m
        .failures
        .iter()
        .map(|(i, e)| {
            let name = m.labels.get(*i).cloned().unwrap_or_default();
            let why = match e {
                ScanError::NotFound => tr("폴더가 없습니다", "folder not found", "フォルダがありません"),
                ScanError::PermissionDenied => {
                    tr("접근 권한이 없습니다", "no permission to read", "アクセス権がありません")
                }
                ScanError::NotADirectory => tr("폴더가 아닙니다", "not a folder", "フォルダではありません"),
                ScanError::Failed(_) => tr("읽지 못했습니다", "could not be read", "読み込めませんでした"),
            };
            format!("{name}: {why}")
        })
        .collect();
    for i in &m.filling {
        let name = m.labels.get(*i).cloned().unwrap_or_default();
        let why = tr(
            "큰 폴더를 읽는 중이라 얕은 폴더의 파일만 표시합니다",
            "still reading this large folder; showing files near the top for now",
            "大きなフォルダを読み込み中のため、浅い階層のファイルのみ表示しています",
        );
        parts.push(format!("{name}: {why}"));
    }
    for i in &m.truncated {
        let name = m.labels.get(*i).cloned().unwrap_or_default();
        let why = tr(
            "하위 폴더가 많아 일부만 표시합니다",
            "too many subfolders; showing only some",
            "サブフォルダが多いため、一部のみ表示しています",
        );
        parts.push(format!("{name}: {why}"));
    }
    parts.join(" · ")
}

/// 목록이 비었을 때 목록 자리에 두는 문구.
fn empty_text(m: &Model) -> Option<&'static str> {
    if !m.view.is_empty() || m.folders.is_empty() {
        None
    } else if m.query.is_empty() {
        Some(tr("폴더가 비어 있습니다", "These folders are empty", "フォルダは空です"))
    } else {
        Some(tr("일치하는 파일이 없습니다", "No matching files", "一致するファイルがありません"))
    }
}

fn home_tilde(path: &str) -> String {
    match std::env::var("HOME") {
        Ok(home) => recentify_core::labels::home_relative(path, &home),
        Err(_) => path.to_string(),
    }
}

// ---- 화면 갱신

/// 모델을 읽어 화면에 반영한다. MODEL을 빌린 채로 AppKit을 부르지 않는다.
fn refresh() {
    MODEL.with(|m| m.borrow_mut().message = None);
    redraw();
}

fn redraw() {
    let (hl, rows, banner, tabs) = MODEL.with(|m| {
        let m = m.borrow();
        (m.hl, m.view.len(), !banner_text(&m).is_empty(), tab_count(&m))
    });
    UI.with(|u| {
        let u = u.borrow();
        let Some(u) = u.as_ref() else { return };
        // 결과 수에 맞춰 창 높이를 바꾼다. 위쪽 가장자리는 제자리에 둔다.
        let lay = layout(rows, banner, tabs);
        u.scroll.setFrame(NSRect::new(NSPoint::new(PAD, lay.list_top), NSSize::new(LIST_W - PAD * 2.0, lay.list_h)));
        let frame = u.panel.frame();
        if (frame.size.height - lay.height).abs() > 0.5 {
            let top = frame.origin.y + frame.size.height;
            let rect =
                NSRect::new(NSPoint::new(frame.origin.x, top - lay.height), NSSize::new(frame.size.width, lay.height));
            u.panel.setFrame_display(rect, false);
            u.panel.invalidateShadow();
        }
        place_tabs(u);
        u.table.reloadData();
        if rows > 0 {
            u.table.selectRowIndexes_byExtendingSelection(&NSIndexSet::indexSetWithIndex(hl), false);
            u.table.scrollRowToVisible(hl as NSInteger);
        }
        NSView::setNeedsDisplay(&u.table, true);
        NSView::setNeedsDisplay(&u.chrome, true);
    });
    sync_preview();
}

// ---- 미리 보기 칸

/// macOS의 `SF_DATALESS`. 내용이 이 Mac에 없는 파일(iCloud에만 있는 파일 등)에 붙는다.
const SF_DATALESS: u32 = 0x4000_0000;

fn cloud_only(meta: &std::fs::Metadata) -> bool {
    use std::os::macos::fs::MetadataExt;
    meta.st_flags() & SF_DATALESS != 0
}

/// 강조한 파일이 바뀌면 미리 보기를 맞춘다. 강조한 행과 이웃 행의 썸네일을 요청하고, 멀어진 행의 요청은 취소한다.
/// 요청은 비동기라 첫 프레임을 늦추지 않는다.
fn sync_preview() {
    let Some(scale) = UI.with(|u| u.borrow().as_ref().map(|u| u.panel.backingScaleFactor())) else { return };
    let wanted: Vec<(isize, String)> = MODEL.with(|m| {
        let m = m.borrow();
        let at = |d: isize| {
            let row = usize::try_from(m.hl as isize + d).ok()?;
            m.view.get(row).and_then(|&i| m.entries.get(i)).map(|e| (d, e.path.clone()))
        };
        THUMB_AHEAD.iter().filter_map(|&d| at(d)).collect()
    });
    let current = wanted.iter().find(|(d, _)| *d == 0).map(|(_, p)| p.clone());
    if SHOWN.with(|s| s.borrow().as_ref().map(|p| p.path.clone())) != current {
        let shown = current.map(|path| {
            let meta = std::fs::metadata(&path).ok();
            Shown { cloud_only: meta.as_ref().is_some_and(cloud_only), size: meta.map(|m| m.len()), path }
        });
        SHOWN.with(|s| *s.borrow_mut() = shown);
    }
    let most = ROW * ROWS as f64 + GAP * 2.0 - PREVIEW_PAD - PREVIEW_TEXT_H;
    let size = NSSize::new(WIDTH - LIST_W - PREVIEW_PAD * 2.0, most);
    THUMBS.with(|t| {
        let mut t = t.borrow_mut();
        t.pending.retain(|(p, request)| {
            let keep = wanted.iter().any(|(_, w)| w == p);
            if !keep {
                request.cancel();
            }
            keep
        });
        for (_, path) in &wanted {
            let known = t.done.iter().any(|(p, _)| p == path) || t.pending.iter().any(|(p, _)| p == path);
            if known || std::fs::metadata(path).is_ok_and(|m| cloud_only(&m)) {
                continue;
            }
            let request = thumb::request(path, size, scale, thumbnail_ready);
            t.pending.push((path.clone(), request));
        }
    });
}

/// 썸네일 요청이 끝났다. 취소한 요청의 응답은 버린다.
fn thumbnail_ready(path: String, image: Option<Retained<NSImage>>) {
    let current = SHOWN.with(|s| s.borrow().as_ref().map(|p| p.path.clone()));
    let kept = THUMBS.with(|t| {
        let mut t = t.borrow_mut();
        let Some(i) = t.pending.iter().position(|(p, _)| *p == path) else { return false };
        t.pending.remove(i);
        t.done.push((path.clone(), image));
        while t.done.len() > THUMB_KEEP {
            // 지금 보이는 파일의 것은 남긴다.
            let Some(old) = t.done.iter().position(|(p, _)| Some(p) != current.as_ref()) else { break };
            t.done.remove(old);
        }
        true
    });
    if kept && current.as_ref() == Some(&path) {
        UI.with(|u| {
            if let Some(u) = u.borrow().as_ref() {
                NSView::setNeedsDisplay(&u.chrome, true);
            }
        });
    }
}

fn drop_preview() {
    SHOWN.with(|s| *s.borrow_mut() = None);
    let old = THUMBS.with(|t| std::mem::take(&mut *t.borrow_mut()));
    for (_, request) in &old.pending {
        request.cancel();
    }
}

/// 파일 크기를 Finder처럼 1000 단위로 적는다.
fn human_size(bytes: u64) -> String {
    const UNITS: [&str; 4] = ["KB", "MB", "GB", "TB"];
    if bytes < 1000 {
        return format!("{bytes} B");
    }
    let mut value = bytes as f64 / 1000.0;
    let mut unit = 0;
    while value >= 999.5 && unit < UNITS.len() - 1 {
        value /= 1000.0;
        unit += 1;
    }
    if value < 9.95 {
        format!("{value:.1} {}", UNITS[unit])
    } else {
        format!("{value:.0} {}", UNITS[unit])
    }
}

#[cfg(test)]
fn is_marked(row: usize) -> bool {
    MODEL.with(|m| {
        let m = m.borrow();
        m.view.get(row).and_then(|&i| m.entries.get(i)).is_some_and(|e| m.marks.contains(&e.path))
    })
}

/// 하단의 단축키 안내(키, 설명). 표시한 파일이 있으면 Return이 몇 개를 넣는지 알려 준다.
/// Tab은 기호(⇥)가 화살표 키로 읽혀서 글자로 적는다.
fn hints(m: &Model) -> Vec<Hint> {
    hints_in(m.marks.len(), current(), &m.keys, m.more)
}

/// 평소에는 가장 자주 쓰는 둘(넣기, 여러 개 고르기)과 ‘⌘ 더 보기’만 둔다. ⌘를 누르고 있으면(`more`) 나머지 동작을 보여 준다.
fn hints_in(marks: usize, lang: Lang, keys: &Keymap, more: bool) -> Vec<Hint> {
    let t = |ko: &str, en: &str, ja: &str| pick(lang, ko, en, ja).to_string();
    let key = |a: Action| keys.get(a).label();
    let one = |key: String, label: String| Hint { keys: vec![key], label };
    let more_hint = one("⌘".to_string(), t("더 보기", "More", "その他"));
    if more {
        return vec![
            one(key(Action::Open), t("열기", "Open", "開く")),
            one(key(Action::Reveal), t("폴더", "Folder", "フォルダ")),
            one(key(Action::CopyFile), t("복사", "Copy", "コピー")),
            one(key(Action::CopyPath), t("경로 복사", "Copy path", "パスをコピー")),
            one(key(Action::Sort), t("정렬", "Sort", "並び順")),
            one(key(Action::Settings), t("설정", "Settings", "設定")),
        ];
    }
    if marks == 0 {
        return vec![
            one(key(Action::Insert), t("넣기", "Insert", "挿入")),
            one(key(Action::Mark), t("여러 개 고르기", "Select several", "複数選択")),
            more_hint,
        ];
    }
    let insert = {
        match lang {
            Lang::Ko => format!("{marks}개 넣기"),
            Lang::En => format!("Insert {marks}"),
            Lang::Ja => format!("{marks}件を挿入"),
        }
    };
    // 고르기 시작했으면 위로 가며 고르는 키도 나란히 알린다. 아래로만 고를 수 있는 것처럼 보이지 않게.
    let keys = vec![key(Action::Mark), key(Action::MarkUp)];
    vec![one(key(Action::Insert), insert), Hint { keys, label: t("더 고르기", "Select more", "さらに選択") }, more_hint]
}

/// 하단 안내 하나: 키 모양 하나 이상과 설명.
struct Hint {
    keys: Vec<String>,
    label: String,
}

impl Hint {
    /// 키 모양 사이의 간격.
    const KEY_GAP: f64 = 4.0;

    fn keys_width(&self) -> f64 {
        self.keys.iter().map(|k| draw::keycap_width(k)).sum::<f64>()
            + Self::KEY_GAP * self.keys.len().saturating_sub(1) as f64
    }

    /// 테스트와 기록에 쓰는 한 줄 표기.
    #[cfg(test)]
    fn plain(&self) -> String {
        format!("{} {}", self.keys.join(" "), self.label)
    }
}

/// ⌘를 누르거나 뗐을 때 하단 안내를 바꾼다.
fn show_more(on: bool) {
    let changed = MODEL.with(|m| {
        let mut m = m.borrow_mut();
        let changed = m.more != on;
        m.more = on;
        changed
    });
    // 바뀌는 것은 하단 줄뿐이다. 목록까지 다시 읽으면 마우스로 내려 둔 스크롤 위치가 강조한 행으로 튄다.
    if changed {
        UI.with(|u| {
            if let Some(u) = u.borrow().as_ref() {
                NSView::setNeedsDisplay(&u.chrome, true);
            }
        });
    }
}

/// 마우스로 행을 누르면 그 행을 강조한 행으로 삼는다. 보이는 강조와 넣는 파일이 어긋나지 않게 한다.
fn follow_clicked_row() {
    let Some(row) = UI.with(|u| u.borrow().as_ref().map(|u| u.table.selectedRow())) else { return };
    let moved = MODEL.with(|m| {
        let mut m = m.borrow_mut();
        let moved = row >= 0 && (row as usize) < m.view.len() && row as usize != m.hl;
        if moved {
            m.hl = row as usize;
        }
        moved
    });
    if moved {
        refresh();
    }
}

fn show_message(text: &str) {
    MODEL.with(|m| m.borrow_mut().message = Some(text.to_string()));
    redraw();
}

// ---- 그리기

const ICON: f64 = 20.0;

/// 목록의 한 행. 종류 아이콘(표시한 행은 넣을 순서 번호), 파일명, 바로 옆에 출처 폴더, 오른쪽 끝에 시각.
fn draw_row(r: NSRect, row: usize) {
    let Some((name, folder, time, mark, on, hit)) = MODEL.with(|m| {
        let m = m.borrow();
        let e = m.view.get(row).and_then(|&i| m.entries.get(i))?;
        let mark = m.marks.iter().position(|p| *p == e.path).map(|n| n + 1);
        let hit = recentify_core::search::hit(&e.name, &m.query);
        Some((e.name.clone(), cell_text(&m, "folder", row), cell_text(&m, "time", row), mark, m.hl == row, hit))
    }) else {
        return;
    };
    let mid = r.origin.y + r.size.height / 2.0;
    let body = NSRect::new(NSPoint::new(r.origin.x, r.origin.y + 1.0), NSSize::new(r.size.width, r.size.height - 2.0));
    if on {
        draw::fill(&draw::rounded(body, 8.0), &draw::wash(0.11));
    } else if mark.is_some() {
        draw::fill(&draw::rounded(body, 8.0), &NSColor::controlAccentColor().colorWithAlphaComponent(0.13));
    }

    let badge = NSRect::new(NSPoint::new(r.origin.x + 10.0, mid - ICON / 2.0), NSSize::new(ICON, ICON));
    match mark {
        Some(n) => {
            draw::fill(&draw::rounded(badge, ICON / 2.0), &NSColor::controlAccentColor());
            let number = draw::text(&n.to_string(), &draw::semibold(11.5), &NSColor::whiteColor());
            draw::line(&number, badge.origin.x, mid, ICON, NSLineBreakMode::ByClipping, NSTextAlignment::Center);
        }
        None => unsafe {
            icon_for(&extension(&name)).drawInRect_fromRect_operation_fraction_respectFlipped_hints(
                badge,
                NSRect::ZERO,
                NSCompositingOperation::SourceOver,
                1.0,
                true,
                None,
            )
        },
    }

    let right = r.origin.x + r.size.width - 12.0;
    // 유리 위에서는 가장 흐린 색(tertiary)이 배경에 묻혀서 둘째 색을 쓴다.
    let time = draw::text(&time, &draw::digits(11.5), &NSColor::secondaryLabelColor());
    let time_w = draw::width(&time);
    draw::line(&time, right - time_w, mid, time_w, NSLineBreakMode::ByClipping, NSTextAlignment::Right);

    // 파일명 바로 옆에 폴더를 붙여, 이름이 짧아도 가운데가 비지 않게 한다.
    let left = badge.origin.x + ICON + 10.0;
    let room = right - time_w - 14.0 - left;
    let label = draw::text(&name, &draw::regular(13.5), &NSColor::labelColor());
    if let Some(hit) = hit {
        draw::emphasize(&label, &name, hit, &draw::semibold(13.5));
    }
    let name = label;
    let folder = draw::text(&folder, &draw::regular(12.0), &NSColor::secondaryLabelColor());
    // 이름이 길면 폴더가 자리를 내준다. 전체 경로는 하단 줄에 있다.
    let name_w = draw::width(&name).min(room);
    draw::line(&name, left, mid, name_w, NSLineBreakMode::ByTruncatingMiddle, NSTextAlignment::Left);
    let rest = room - name_w - 10.0;
    if rest >= 36.0 {
        draw::line(
            &folder,
            left + name_w + 10.0,
            mid + 0.5,
            rest,
            NSLineBreakMode::ByTruncatingTail,
            NSTextAlignment::Left,
        );
    }
}

/// 바탕 위의 고정 요소. 검색 줄 오른쪽의 알약, 알림 줄, 빈 상태 문구, 하단의 경로와 키 안내.
fn draw_chrome(b: NSRect) {
    let (sort, marks, banner, empty, path, message, hints, rows, shown, tabs) = MODEL.with(|m| {
        let m = m.borrow();
        let entry = m.view.get(m.hl).and_then(|&i| m.entries.get(i));
        let path = entry.map(|e| home_tilde(&e.path)).unwrap_or_default();
        let shown = entry.map(|e| (e.path.clone(), e.name.clone(), cell_text(&m, "time", m.hl)));
        let (marks, rows) = (m.marks.len(), m.view.len());
        (
            sort_label(m.key),
            marks,
            banner_text(&m),
            empty_text(&m),
            path,
            m.message.clone(),
            hints(&m),
            rows,
            shown,
            tab_count(&m),
        )
    });
    let (w, h) = (b.size.width, b.size.height);
    if OFFSCREEN.with(|o| o.get()) {
        draw::fill(&draw::rounded(b, RADIUS), &NSColor::windowBackgroundColor());
    }
    let lay = layout(rows, !banner.is_empty(), tabs);
    let line = NSColor::separatorColor();
    let (second, third) = (NSColor::secondaryLabelColor(), NSColor::tertiaryLabelColor());

    // 검색 줄: 정렬 기준과 표시한 개수
    draw::hairline(0.0, w, SEARCH_H, &line);
    let mid = SEARCH_H / 2.0;
    let sort = draw::text(sort, &draw::medium(11.5), &second);
    let sort_key = MODEL.with(|m| m.borrow().keys.get(Action::Sort).label());
    let key = draw::text(&format!("  {sort_key}"), &draw::medium(10.5), &third);
    let left = draw::pill(&[&sort, &key], w - 12.0 - GEAR, mid, &draw::wash(0.07));
    if marks > 0 {
        let label = match current() {
            Lang::Ko => format!("{marks}개 선택"),
            Lang::En => format!("{marks} selected"),
            Lang::Ja => format!("{marks}件選択"),
        };
        let count = draw::text(&label, &draw::semibold(11.5), &NSColor::whiteColor());
        draw::pill(&[&count], left - 6.0, mid, &NSColor::controlAccentColor());
    }

    if !banner.is_empty() {
        let t = draw::text(&banner, &draw::regular(11.5), &NSColor::systemOrangeColor());
        draw::line(
            &t,
            16.0,
            SEARCH_H + BANNER_H / 2.0 + 2.0,
            w - 32.0,
            NSLineBreakMode::ByTruncatingTail,
            NSTextAlignment::Left,
        );
    }
    if let Some(text) = empty {
        let t = draw::text(text, &draw::regular(13.0), &second);
        draw::line(&t, 0.0, lay.list_top + lay.list_h / 2.0, w, NSLineBreakMode::ByClipping, NSTextAlignment::Center);
    }

    if let (true, Some((full, name, time))) = (lay.preview, shown) {
        let top = lay.list_top - GAP;
        let area = NSRect::new(NSPoint::new(LIST_W, top), NSSize::new(w - LIST_W, h - FOOT_H - top));
        draw_preview(area, &full, &name, &time);
    }

    // 하단 줄: 왼쪽에 강조한 파일의 경로(또는 잠깐 알리는 문구), 오른쪽에 키 안내
    let top = h - FOOT_H;
    draw::hairline(0.0, w, top, &line);
    let mid = top + FOOT_H / 2.0;
    let labels: Vec<draw::Text> = hints.iter().map(|h| draw::text(&h.label, &draw::regular(11.5), &second)).collect();
    let total: f64 = hints.iter().zip(&labels).map(|(h, l)| h.keys_width() + 5.0 + draw::width(l)).sum::<f64>()
        + 12.0 * hints.len().saturating_sub(1) as f64;
    let mut x = w - 14.0 - total;
    let hints_left = x;
    for (h, l) in hints.iter().zip(&labels) {
        for k in &h.keys {
            x += draw::keycap(k, x, mid) + Hint::KEY_GAP;
        }
        x += 5.0 - Hint::KEY_GAP;
        x += draw::at(l, x, mid) + 12.0;
    }
    let (text, color, mode) = match &message {
        Some(m) => (m.as_str(), NSColor::systemOrangeColor(), NSLineBreakMode::ByTruncatingTail),
        None => (path.as_str(), second.clone(), NSLineBreakMode::ByTruncatingHead),
    };
    let t = draw::text(text, &draw::regular(11.0), &color);
    draw::line(&t, 16.0, mid, hints_left - 16.0 - 16.0, mode, NSTextAlignment::Left);
}

/// 미리 보기 칸. 강조한 파일의 썸네일(없으면 종류 아이콘)과 이름, 크기·시각.
fn draw_preview(area: NSRect, path: &str, name: &str, time: &str) {
    let (size, cloud_only) = SHOWN.with(|s| match s.borrow().as_ref() {
        Some(p) if p.path == path => (p.size, p.cloud_only),
        _ => (None, false),
    });
    // 받은 그림이 있으면 그림, 만들 수 없는 파일이면 종류 아이콘. 아직 기다리는 중이면 비워 둔다.
    // 기다리는 동안 아이콘을 보여 주면 행을 옮길 때마다 아이콘이 깜빡였다가 그림으로 바뀐다.
    let thumb = THUMBS.with(|t| t.borrow().done.iter().find(|(p, _)| p == path).map(|(_, image)| image.clone()));
    let line = NSColor::separatorColor();
    let edge = NSRect::new(area.origin, NSSize::new(1.0, area.size.height));
    draw::fill(&NSBezierPath::bezierPathWithRect(edge), &line);
    let x = area.origin.x + PREVIEW_PAD;
    let w = area.size.width - PREVIEW_PAD * 2.0;
    let frame = NSRect::new(
        NSPoint::new(x, area.origin.y + PREVIEW_PAD),
        NSSize::new(w, area.size.height - PREVIEW_PAD - PREVIEW_TEXT_H),
    );
    let centered = |iw: f64, ih: f64| {
        let left = (frame.origin.x + (frame.size.width - iw) / 2.0).round();
        let top = (frame.origin.y + (frame.size.height - ih) / 2.0).round();
        NSRect::new(NSPoint::new(left, top), NSSize::new(iw.round(), ih.round()))
    };
    let paint = |image: &NSImage, r: NSRect| unsafe {
        image.drawInRect_fromRect_operation_fraction_respectFlipped_hints(
            r,
            NSRect::ZERO,
            NSCompositingOperation::SourceOver,
            1.0,
            true,
            None,
        )
    };
    match thumb {
        Some(Some(image)) => {
            // 칸 안에 비율을 지켜 넣는다. 작은 그림을 키우지는 않는다.
            let s = image.size();
            let k = (frame.size.width / s.width.max(1.0)).min(frame.size.height / s.height.max(1.0)).min(1.0);
            let r = centered(s.width * k, s.height * k);
            NSGraphicsContext::saveGraphicsState_class();
            draw::rounded(r, 6.0).addClip();
            paint(&image, r);
            NSGraphicsContext::restoreGraphicsState_class();
            let inner = NSRect::new(
                NSPoint::new(r.origin.x + 0.5, r.origin.y + 0.5),
                NSSize::new(r.size.width - 1.0, r.size.height - 1.0),
            );
            draw::stroke(&draw::rounded(inner, 6.0), &line);
        }
        Some(None) => paint(&icon_for(&extension(name)), centered(64.0, 64.0)),
        None if cloud_only => paint(&icon_for(&extension(name)), centered(64.0, 64.0)),
        None => {}
    }
    let base = frame.origin.y + frame.size.height;
    let title = draw::text(name, &draw::semibold(13.0), &NSColor::labelColor());
    draw::line(&title, x, base + 20.0, w, NSLineBreakMode::ByTruncatingMiddle, NSTextAlignment::Center);
    let detail = if cloud_only {
        tr(
            "iCloud에만 있어 미리 보지 않습니다",
            "In iCloud only, so there is no preview",
            "iCloudにのみあるためプレビューしません",
        )
        .to_string()
    } else {
        match size {
            Some(bytes) => format!("{} · {time}", human_size(bytes)),
            None => time.to_string(),
        }
    };
    let detail = draw::text(&detail, &draw::regular(11.5), &NSColor::secondaryLabelColor());
    draw::line(&detail, x, base + 38.0, w, NSLineBreakMode::ByTruncatingTail, NSTextAlignment::Center);
}

/// 팝업의 바탕. macOS 26 이상은 시스템 유리(Liquid Glass), 그 전은 반투명 재질이다.
fn backdrop(mtm: MainThreadMarker, bounds: NSRect, chrome: &Chrome) -> Retained<NSView> {
    if AnyClass::get(c"NSGlassEffectView").is_some() {
        let glass = NSGlassEffectView::initWithFrame(NSGlassEffectView::alloc(mtm), bounds);
        // 모서리는 창이 깎는다. 유리에 따로 반경을 주면 창의 모서리와 어긋나 틈이 보인다.
        glass.setCornerRadius(0.0);
        glass.setContentView(Some(chrome));
        return Retained::into_super(glass);
    }
    let effect = NSVisualEffectView::new(mtm);
    effect.setFrame(bounds);
    effect.setMaterial(NSVisualEffectMaterial::Popover);
    effect.setBlendingMode(NSVisualEffectBlendingMode::BehindWindow);
    effect.setState(NSVisualEffectState::Active);
    effect.addSubview(chrome);
    Retained::into_super(effect)
}

// ---- 동작

fn move_highlight(delta: isize) {
    MODEL.with(|m| {
        let mut m = m.borrow_mut();
        if m.view.is_empty() {
            return;
        }
        let max = m.view.len() as isize - 1;
        m.hl = (m.hl as isize + delta).clamp(0, max) as usize;
    });
    refresh();
}

/// 강조한 파일의 표시를 바꾸고 강조를 `step`만큼 옮긴다(Tab은 아래로, ⇧Tab은 위로).
/// 연달아 눌러 이어진 파일 여러 개를 고를 수 있다.
fn toggle_mark(step: isize) {
    MODEL.with(|m| {
        let mut m = m.borrow_mut();
        let Some(path) = m.view.get(m.hl).and_then(|&i| m.entries.get(i)).map(|e| e.path.clone()) else { return };
        match m.marks.iter().position(|p| *p == path) {
            Some(i) => {
                m.marks.remove(i);
            }
            None => m.marks.push(path),
        }
        let last = m.view.len() as isize - 1;
        m.hl = (m.hl as isize + step).clamp(0, last) as usize;
        if std::env::var_os("RECENTIFY_TRACE").is_some() {
            eprintln!("mark marks={} rows={} hl={}", m.marks.len(), m.view.len(), m.hl);
        }
    });
    refresh();
}

fn cycle_sort() {
    MODEL.with(|m| {
        let mut m = m.borrow_mut();
        m.key = m.key.next();
        let (key, now) = (m.key, m.now);
        order::sort(&mut m.entries, key, now);
        rebuild_index(&mut m);
    });
    refresh();
}

/// 넣거나 복사하거나 열 파일. 표시한 파일이 있으면 표시한 순서대로, 없으면 강조한 파일 하나.
fn chosen(m: &Model) -> Vec<String> {
    if m.marks.is_empty() {
        m.view.get(m.hl).and_then(|&i| m.entries.get(i)).map(|e| vec![e.path.clone()]).unwrap_or_default()
    } else {
        m.marks.clone()
    }
}

/// ⌘Return: 고른 파일을 기본 앱으로 연다. 하나라도 열 수 없으면 아무것도 열지 않고 이유를 알린다.
fn open_selected() {
    let paths = MODEL.with(|m| chosen(&m.borrow()));
    if paths.is_empty() {
        return;
    }
    let trace = std::env::var_os("RECENTIFY_TRACE").is_some();
    let name =
        |p: &str| std::path::Path::new(p).file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default();
    if let Some(gone) = paths.iter().find(|p| !std::path::Path::new(p).is_file()) {
        show_message(&format!(
            "{}: {}",
            tr("파일이 사라졌습니다", "The file no longer exists", "ファイルがなくなりました"),
            home_tilde(gone)
        ));
        return;
    }
    for p in &paths {
        let why = match open::refusal(p) {
            Some(open::Refusal::Runs) => tr(
                "열면 실행되는 파일이라 열지 않았습니다",
                "Not opened because opening it would run it",
                "開くと実行されるファイルのため、開きませんでした",
            ),
            Some(open::Refusal::NoApp) => tr(
                "이 종류를 열 앱이 없습니다",
                "No app can open this kind of file",
                "この種類を開けるアプリがありません",
            ),
            None => continue,
        };
        if trace {
            eprintln!("open refused={:?}", open::refusal(p));
        }
        show_message(&format!("{why}: {}", name(p)));
        return;
    }
    // 여는 순간 다른 앱이 앞으로 나오면서 팝업이 닫힐 수 있다. 닫힌 뒤에는 알릴 자리가 없으므로 먼저 모두 연다.
    let opened = paths.iter().filter(|p| open::open(p)).count();
    if trace {
        eprintln!("open asked={} opened={opened}", paths.len());
    }
    if opened < paths.len() && is_open() {
        show_message(tr(
            "열지 못한 파일이 있습니다.",
            "Some files could not be opened.",
            "開けなかったファイルがあります。",
        ));
        return;
    }
    close();
}

/// ⌘R: 고른 파일이 든 폴더를 Finder에서 열고 그 파일을 선택한다. 사라진 파일이 있으면 아무것도 하지 않고 알린다.
fn reveal_selected() {
    let paths = MODEL.with(|m| chosen(&m.borrow()));
    if paths.is_empty() {
        return;
    }
    if let Some(gone) = paths.iter().find(|p| !std::path::Path::new(p).exists()) {
        show_message(&format!(
            "{}: {}",
            tr("파일이 사라졌습니다", "The file no longer exists", "ファイルがなくなりました"),
            home_tilde(gone)
        ));
        return;
    }
    if std::env::var_os("RECENTIFY_TRACE").is_some() {
        eprintln!("reveal files={}", paths.len());
    }
    open::reveal(&paths);
    close();
}

/// 고른 파일로 할 일.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Act {
    /// 호출한 앱에 파일 주소와 경로 글자를 붙여넣는다(Return). 무엇을 받을지는 그 앱이 고른다.
    Insert,
    /// Finder처럼 파일로 복사한다(⌘C).
    CopyFiles,
    /// 경로 글자만 복사한다(⌘⇧C).
    CopyPath,
}

fn accept(act: Act) {
    let (paths, pid) = MODEL.with(|m| {
        let m = m.borrow();
        (chosen(&m), m.target_pid)
    });
    if paths.is_empty() {
        return; // 결과와 선택이 모두 비어 있으면 아무 동작도 하지 않는다.
    }
    // 삽입 직전에 파일이 그대로 있는지 다시 확인한다.
    if let Some(gone) = paths.iter().find(|p| !std::path::Path::new(p).is_file()) {
        show_message(&format!(
            "{}: {}",
            tr("파일이 사라졌습니다", "The file no longer exists", "ファイルがなくなりました"),
            home_tilde(gone)
        ));
        return;
    }
    let text = match insertion_text(&paths) {
        Ok(t) => t,
        Err(InsertionError::UnsafeCharacter(_)) => {
            show_message(tr(
                "경로에 줄바꿈 같은 제어 문자가 있어 넣지 않았습니다.",
                "Not inserted: the path contains a control character such as a line break.",
                "パスに改行などの制御文字があるため、挿入しませんでした。",
            ));
            return;
        }
        Err(_) => return,
    };
    match act {
        Act::CopyFiles => {
            if !paste::copy_files(&paths, &text) {
                show_message(tr(
                    "클립보드에 복사하지 못했습니다.",
                    "Could not copy to the clipboard.",
                    "クリップボードにコピーできませんでした。",
                ));
                return;
            }
            if std::env::var_os("RECENTIFY_TRACE").is_some() {
                eprintln!("copy files={}", paths.len());
            }
            close();
            return;
        }
        Act::CopyPath => {
            paste::copy(&text);
            if std::env::var_os("RECENTIFY_TRACE").is_some() {
                eprintln!("copy path_text files={}", paths.len());
            }
            close();
            return;
        }
        Act::Insert => {}
    }
    if !paste::can_post_keys() {
        // 넣으려는 바로 그때 macOS의 권한 요청 창도 띄운다(시스템 설정의 목록에 이 앱이 올라간다).
        paste::request_access();
        let copy = MODEL.with(|m| m.borrow().keys.get(Action::CopyFile).label());
        show_message(&match current() {
            Lang::Ko => format!("손쉬운 사용 권한이 없어 자동으로 넣을 수 없습니다. {copy}로 복사할 수 있습니다."),
            Lang::En => {
                format!(
                    "The Accessibility permission is missing, so it cannot be inserted. You can copy it with {copy}."
                )
            }
            Lang::Ja => format!("アクセシビリティの権限がないため、自動で挿入できません。{copy}でコピーできます。"),
        });
        return;
    }
    let front = NSWorkspace::sharedWorkspace().frontmostApplication().map(|a| a.processIdentifier());
    if front != Some(pid) {
        let copy = MODEL.with(|m| m.borrow().keys.get(Action::CopyFile).label());
        show_message(&match current() {
            Lang::Ko => format!("호출한 앱이 바뀌어 넣지 않았습니다. {copy}로 복사할 수 있습니다."),
            Lang::En => format!("Not inserted because the app in front changed. You can copy it with {copy}."),
            Lang::Ja => format!("呼び出したアプリが変わったため、挿入しませんでした。{copy}でコピーできます。"),
        });
        return;
    }
    close();
    paste::paste_into(pid, &paths, &text, crate::after_ms);
}

pub fn is_open() -> bool {
    UI.with(|u| u.borrow().is_some())
}

pub fn close() {
    // 닫는 중에 windowDidResignKey가 다시 들어와도 한 번만 처리되도록 먼저 꺼낸다.
    if let Some(ui) = UI.with(|u| u.borrow_mut().take()) {
        ui.panel.setDelegate(None);
        if let Some(t) = &ui.tabs {
            ui.panel.removeChildWindow(&t.window);
            t.window.orderOut(None);
            t.window.close();
        }
        ui.panel.orderOut(None);
        ui.panel.close();
    }
    drop_preview();
    MODEL.with(|m| *m.borrow_mut() = Model::default());
    ICONS.with(|c| c.borrow_mut().clear());
}

pub fn toggle(mtm: MainThreadMarker, settings: crate::settings::Loaded) {
    if is_open() {
        close();
    } else {
        open(mtm, settings);
    }
}

fn open(mtm: MainThreadMarker, settings: crate::settings::Loaded) {
    let trace = std::env::var_os("RECENTIFY_TRACE").is_some();
    let t_enter = recentify_core::scan::now();
    let target_pid = NSWorkspace::sharedWorkspace().frontmostApplication().map(|a| a.processIdentifier()).unwrap_or(0);
    let now = recentify_core::scan::now();
    let key = settings.config.sort;
    let config = &settings.config;
    if settings.error.is_none() {
        crate::indexer::keep_only(&config.folders);
    }
    // 폴더가 있는 그룹. 마지막에 고른 그룹으로 연다.
    let groups = config.groups();
    let tabs = MODEL.with(|m| {
        let mut m = m.borrow_mut();
        *m = Model {
            all_folders: config.folders.clone(),
            groups,
            group: config.shown_group(),
            keys: config.keys.clone(),
            notice: settings.error,
            key,
            now,
            target_pid,
            ..Model::default()
        };
        fill(&mut m);
        tab_count(&m)
    });
    let width = WIDTH;

    let t_scan = recentify_core::scan::now();

    // 가장 큰 높이로 만들고, 첫 refresh()가 결과 수에 맞춰 줄인다.
    let lay = layout(ROWS, false, 0);
    let height = lay.height;
    let screen = NSScreen::mainScreen(mtm)
        .map(|s| s.visibleFrame())
        .unwrap_or(NSRect::new(NSPoint::new(0.0, 0.0), NSSize::new(1440.0, 900.0)));
    // 화면 가로 중앙, 가장 클 때의 창 가운데가 위에서 45% 지점. 활성 창 기준 배치는 다음 단계에서 넣는다.
    let x = screen.origin.x + (screen.size.width - width) / 2.0;
    let y = screen.origin.y + screen.size.height * (1.0 - CENTER_FROM_TOP) - height / 2.0;
    let rect = NSRect::new(NSPoint::new(x, y), NSSize::new(width, height));

    // 제목 막대를 숨긴 '제목 있는' 창이다. 테두리 없는 창은 시스템이 모양을 네모로 알아서,
    // 키 창이 되면 둥근 바탕 바깥에 네모난 그림자 선이 생긴다. 모서리와 그림자는 시스템 창의 것을 그대로 쓴다.
    let style =
        NSWindowStyleMask::Titled | NSWindowStyleMask::NonactivatingPanel | NSWindowStyleMask::FullSizeContentView;
    let panel: Retained<Panel> = unsafe {
        msg_send![Panel::alloc(mtm), initWithContentRect: rect, styleMask: style, backing: NSBackingStoreType::Buffered, defer: false]
    };
    unsafe { panel.setReleasedWhenClosed(false) };
    panel.setFloatingPanel(true);
    panel.setLevel(3); // NSFloatingWindowLevel
    panel.setOpaque(false);
    panel.setBackgroundColor(Some(&NSColor::clearColor()));
    panel.setHasShadow(true);
    panel.setTitlebarAppearsTransparent(true);
    panel.setTitleVisibility(objc2_app_kit::NSWindowTitleVisibility::Hidden);
    panel.setMovable(false);
    panel.setAnimationBehavior(objc2_app_kit::NSWindowAnimationBehavior::None);
    for button in [
        objc2_app_kit::NSWindowButton::CloseButton,
        objc2_app_kit::NSWindowButton::MiniaturizeButton,
        objc2_app_kit::NSWindowButton::ZoomButton,
    ] {
        if let Some(button) = panel.standardWindowButton(button) {
            button.setHidden(true);
        }
    }
    panel.setCollectionBehavior(
        NSWindowCollectionBehavior::CanJoinAllSpaces | NSWindowCollectionBehavior::FullScreenAuxiliary,
    );

    let bounds = NSRect::new(NSPoint::new(0.0, 0.0), NSSize::new(width, height));
    let chrome: Retained<Chrome> = unsafe { msg_send![Chrome::alloc(mtm), initWithFrame: bounds] };
    chrome.setAutoresizingMask(
        NSAutoresizingMaskOptions::ViewWidthSizable | NSAutoresizingMaskOptions::ViewHeightSizable,
    );
    panel.setContentView(Some(&backdrop(mtm, bounds, &chrome)));

    let controller: Retained<Controller> = unsafe { msg_send![Controller::alloc(mtm), init] };

    // 검색 줄: 돋보기와 검색 필드. 오른쪽 알약은 Chrome이 그린다.
    if let Some(glass) =
        NSImage::imageWithSystemSymbolName_accessibilityDescription(&NSString::from_str("magnifyingglass"), None)
    {
        let icon = NSImageView::imageViewWithImage(&glass, mtm);
        icon.setFrame(NSRect::new(NSPoint::new(15.0, (SEARCH_H - 20.0) / 2.0), NSSize::new(20.0, 20.0)));
        icon.setSymbolConfiguration(Some(&NSImageSymbolConfiguration::configurationWithPointSize_weight(
            15.0,
            unsafe { NSFontWeightMedium },
        )));
        icon.setContentTintColor(Some(&NSColor::secondaryLabelColor()));
        chrome.addSubview(&icon);
    }
    let field = NSTextField::new(mtm);
    field.setFrame(NSRect::new(
        NSPoint::new(42.0, (SEARCH_H - 24.0) / 2.0),
        NSSize::new(width - 42.0 - 210.0 - GEAR, 24.0),
    ));
    field.setFont(Some(&NSFont::systemFontOfSize(17.0)));
    field.setBezeled(false);
    field.setDrawsBackground(false);
    field.setFocusRingType(objc2_app_kit::NSFocusRingType::None);
    field.setPlaceholderString(Some(&NSString::from_str(tr(
        "최근 파일 검색",
        "Search recent files",
        "最近のファイルを検索",
    ))));
    unsafe { field.setDelegate(Some(ProtocolObject::from_ref(&*controller))) };
    chrome.addSubview(&field);

    // 설정 단추. ⌘,와 같다. 키보드 포커스는 받지 않아 검색 필드가 계속 입력을 받는다.
    if let Some(image) =
        NSImage::imageWithSystemSymbolName_accessibilityDescription(&NSString::from_str("gearshape"), None)
    {
        let gear = unsafe {
            objc2_app_kit::NSButton::buttonWithImage_target_action(
                &image,
                Some(&controller),
                Some(sel!(openSettings:)),
                mtm,
            )
        };
        gear.setBordered(false);
        gear.setRefusesFirstResponder(true);
        gear.setSymbolConfiguration(Some(&NSImageSymbolConfiguration::configurationWithPointSize_weight(
            14.0,
            unsafe { NSFontWeightMedium },
        )));
        gear.setContentTintColor(Some(&NSColor::secondaryLabelColor()));
        gear.setToolTip(Some(&NSString::from_str(&format!(
            "{} ({})",
            tr("설정", "Settings", "設定"),
            settings.config.keys.get(Action::Settings).label()
        ))));
        gear.setFrame(NSRect::new(NSPoint::new(width - 10.0 - 24.0, (SEARCH_H - 24.0) / 2.0), NSSize::new(24.0, 24.0)));
        chrome.addSubview(&gear);
    }

    // 목록: 열 하나짜리 표. 행은 ListTable이 직접 그린다.
    let table: Retained<ListTable> = unsafe { msg_send![ListTable::alloc(mtm), initWithFrame: NSRect::ZERO] };
    let col = NSTableColumn::initWithIdentifier(NSTableColumn::alloc(mtm), &NSString::from_str("row"));
    col.setWidth(LIST_W - PAD * 2.0);
    col.setEditable(false); // 두 번 눌러도 셀 편집으로 들어가지 않게 한다. 들어가면 검색 필드가 키 입력을 잃는다.
    table.addTableColumn(&col);
    table.setHeaderView(None);
    table.setStyle(objc2_app_kit::NSTableViewStyle::Plain);
    table.setSelectionHighlightStyle(objc2_app_kit::NSTableViewSelectionHighlightStyle::None);
    table.setColumnAutoresizingStyle(objc2_app_kit::NSTableViewColumnAutoresizingStyle::NoColumnAutoresizing);
    table.setIntercellSpacing(NSSize::new(0.0, 0.0));
    table.setRowHeight(ROW);
    table.setBackgroundColor(&NSColor::clearColor());
    table.setRefusesFirstResponder(true);
    table.setFocusRingType(objc2_app_kit::NSFocusRingType::None);
    unsafe { table.setDataSource(Some(ProtocolObject::from_ref(&*controller))) };
    unsafe { table.setDelegate(Some(ProtocolObject::from_ref(&*controller))) };
    unsafe { table.setTarget(Some(&controller)) };
    unsafe { table.setDoubleAction(Some(sel!(rowDoubleClicked:))) };
    let scroll = NSScrollView::new(mtm);
    scroll.setFrame(NSRect::new(NSPoint::new(PAD, lay.list_top), NSSize::new(LIST_W - PAD * 2.0, lay.list_h)));
    scroll.setDrawsBackground(false);
    scroll.setHasVerticalScroller(true);
    scroll.setScrollerStyle(objc2_app_kit::NSScrollerStyle::Overlay);
    scroll.setDocumentView(Some(&table));
    chrome.addSubview(&scroll);

    panel.setDelegate(Some(ProtocolObject::from_ref(&*controller)));
    let tabs = (tabs > 0).then(|| build_tabs(mtm, &panel, tabs));
    UI.with(|u| {
        *u.borrow_mut() = Some(Ui {
            panel: panel.clone(),
            chrome,
            scroll,
            table,
            field: field.clone(),
            tabs,
            _controller: controller,
        })
    });
    refresh();
    let t_built = recentify_core::scan::now();
    // 확인용: RECENTIFY_PREVIEW가 있으면 포커스를 가져오지 않고 띄우기만 한다(쉼표로 나눈 조작: tab, down, light, dark, q=검색어).
    if let Ok(steps) = std::env::var("RECENTIFY_PREVIEW") {
        preview(&panel, &field, &steps);
        return;
    }
    panel.makeKeyAndOrderFront(None);
    panel.makeFirstResponder(Some(&field));

    // 측정용: 첫 프레임을 그린 시각을 남긴다. 평소에는 아무것도 출력하지 않는다.
    if trace {
        let t_shown = recentify_core::scan::now();
        panel.displayIfNeeded();
        objc2_quartz_core::CATransaction::flush();
        let t_frame = recentify_core::scan::now();
        let files = MODEL.with(|m| m.borrow().entries.len());
        let ms = |a: Nanos, b: Nanos| (b - a) as f64 / 1e6;
        eprintln!(
            "frame_ns={t_frame} enter_ns={t_enter} files={files} scan_ms={:.1} build_ms={:.1} show_ms={:.1} draw_ms={:.1}",
            ms(t_enter, t_scan),
            ms(t_scan, t_built),
            ms(t_built, t_shown),
            ms(t_shown, t_frame)
        );
    }
}

/// 화면 확인용. 팝업을 키 창으로 만들지 않고 앞에 띄운 뒤 창 번호를 알린다. 사용자의 입력을 가로채지 않는다.
fn preview(panel: &Panel, field: &NSTextField, steps: &str) {
    for step in steps.split(',') {
        match step.trim() {
            "tab" => toggle_mark(1),
            "down" => move_highlight(1),
            "sort" => cycle_sort(),
            "cmd" => show_more(true),
            "key" => {}
            "light" | "dark" => {
                let name = unsafe {
                    if step == "light" {
                        objc2_app_kit::NSAppearanceNameAqua
                    } else {
                        objc2_app_kit::NSAppearanceNameDarkAqua
                    }
                };
                let look = NSAppearance::appearanceNamed(name);
                panel.setAppearance(look.as_deref());
                UI.with(|u| {
                    if let Some(t) = u.borrow().as_ref().and_then(|u| u.tabs.as_ref()) {
                        t.window.setAppearance(look.as_deref());
                    }
                });
            }
            s => {
                // png=, shot=, cycle=, wait= 은 여기서 할 일이 없다(끝에서, 또는 시작할 때 따로 읽는다).
                if let Some(g) = s.strip_prefix('g').and_then(|n| n.parse::<u8>().ok()) {
                    switch_group(g);
                } else if let Some(q) = s.strip_prefix("q=") {
                    field.setStringValue(&NSString::from_str(q));
                    MODEL.with(|m| {
                        let mut m = m.borrow_mut();
                        m.query = q.to_string();
                        refilter(&mut m);
                    });
                    refresh();
                }
            }
        }
    }
    if let Some(out) = steps.split(',').find_map(|s| s.trim().strip_prefix("png=")) {
        // 썸네일이 올 시간을 준 뒤에 그린다. 지금은 메인 큐의 작업 안이라 여기서 기다리면 썸네일 완료가 들어오지 못한다.
        let out = out.to_string();
        crate::after_ms(1200, Box::new(move || std::process::exit(if snapshot(&out) { 0 } else { 1 })));
        return;
    }
    // key: 실제 호출처럼 키 창으로 띄운다. 키 창일 때만 달라지는 모습(그림자, 테두리)을 볼 때만 쓴다. 입력을 잠깐 가로챈다.
    if steps.split(',').any(|s| s.trim() == "key") {
        panel.makeKeyAndOrderFront(None);
        panel.makeFirstResponder(Some(field));
    } else {
        panel.orderFrontRegardless();
    }
    eprintln!("preview_window={}", panel.windowNumber());
    // shot=<파일>: 화면에 뜬 모습을 그대로 찍고 끝낸다. 유리와 그룹 탭처럼 그림으로 내보낼 수 없는 것을 볼 때 쓴다.
    if let Some(out) = steps.split(',').find_map(|s| s.trim().strip_prefix("shot=")) {
        let (out, frame) = (out.to_string(), panel.frame());
        let screen_h = NSScreen::screens(panel.mtm()).firstObject().map_or(0.0, |s| s.frame().size.height);
        crate::after_ms(1500, Box::new(move || std::process::exit(if capture(frame, screen_h, &out) { 0 } else { 1 })));
    }
}

/// 확인용: 화면에서 팝업과 그 둘레를 PNG로 찍는다. 화면 기록 권한이 없으면 이 앱의 창과 배경 화면만 찍힌다.
/// `frame`은 팝업 창의 자리(아래에서 위로 센 화면 좌표), `screen_h`는 주 화면의 높이다.
fn capture(frame: NSRect, screen_h: f64, out: &str) -> bool {
    use std::ffi::c_void;
    #[link(name = "CoreGraphics", kind = "framework")]
    extern "C" {
        fn CGWindowListCreateImage(bounds: NSRect, list: u32, window: u32, image: u32) -> *mut c_void;
        fn CGImageRelease(image: *mut c_void);
    }
    #[link(name = "ImageIO", kind = "framework")]
    extern "C" {
        fn CGImageDestinationCreateWithURL(
            url: *const c_void,
            kind: *const c_void,
            count: usize,
            options: *const c_void,
        ) -> *mut c_void;
        fn CGImageDestinationAddImage(dest: *mut c_void, image: *mut c_void, properties: *const c_void);
        fn CGImageDestinationFinalize(dest: *mut c_void) -> bool;
    }
    #[link(name = "CoreFoundation", kind = "framework")]
    extern "C" {
        fn CFRelease(object: *const c_void);
    }
    const MARGIN: f64 = 44.0;
    // 창 목록 API는 주 화면의 왼쪽 위에서 아래로 센다.
    let bounds = NSRect::new(
        NSPoint::new(frame.origin.x - TAB_OUT - MARGIN, screen_h - frame.origin.y - frame.size.height - MARGIN),
        NSSize::new(frame.size.width + TAB_OUT + MARGIN * 2.0, frame.size.height + MARGIN * 2.0),
    );
    let url = objc2_foundation::NSURL::fileURLWithPath(&NSString::from_str(out));
    let kind = NSString::from_str("public.png");
    unsafe {
        // 화면에 있는 창만(1), 특정 창을 기준으로 하지 않고(0), 기본 그림 옵션(0).
        let image = CGWindowListCreateImage(bounds, 1, 0, 0);
        if image.is_null() {
            return false;
        }
        let dest = CGImageDestinationCreateWithURL(
            Retained::as_ptr(&url).cast(),
            Retained::as_ptr(&kind).cast(),
            1,
            std::ptr::null(),
        );
        let done = !dest.is_null() && {
            CGImageDestinationAddImage(dest, image, std::ptr::null());
            CGImageDestinationFinalize(dest)
        };
        if !dest.is_null() {
            CFRelease(dest);
        }
        CGImageRelease(image);
        done
    }
}

/// 팝업을 화면에 올리지 않고 PNG로 뽑는다. 배치와 글자를 확인하는 데만 쓴다. 유리의 모습은 실제 화면에서 봐야 한다.
fn snapshot(out: &str) -> bool {
    OFFSCREEN.with(|o| o.set(true));
    let Some(chrome) = UI.with(|u| u.borrow().as_ref().map(|u| u.chrome.clone())) else { return false };
    chrome.layoutSubtreeIfNeeded();
    let bounds = chrome.bounds();
    let Some(rep) = chrome.bitmapImageRepForCachingDisplayInRect(bounds) else { return false };
    chrome.cacheDisplayInRect_toBitmapImageRep(bounds, &rep);
    let png = unsafe {
        rep.representationUsingType_properties(
            objc2_app_kit::NSBitmapImageFileType::PNG,
            &objc2_foundation::NSDictionary::new(),
        )
    };
    png.is_some_and(|data| data.writeToFile_atomically(&NSString::from_str(out), true))
}

#[cfg(test)]
mod tests {
    use super::*;

    /// 창 높이는 결과 수를 따르되 6행보다 작아지지도, 8행보다 커지지도 않는다.
    /// 결과가 없으면 미리 보기 칸 없이 한 행 높이다. 알림 줄이 있으면 그 높이만큼 목록이 내려간다.
    #[test]
    fn layout_follows_result_count() {
        let chrome = SEARCH_H + GAP * 2.0 + FOOT_H;
        assert_eq!((layout(0, false, 0).height, layout(0, false, 0).preview), (chrome + ROW, false));
        assert_eq!((layout(1, false, 0).height, layout(1, false, 0).preview), (chrome + ROW * MIN_ROWS as f64, true));
        assert_eq!(layout(7, false, 0).height, chrome + ROW * 7.0);
        assert_eq!(layout(ROWS, false, 0).height, chrome + ROW * ROWS as f64);
        assert_eq!(layout(ROWS + 500, false, 0).height, layout(ROWS, false, 0).height);
        let (plain, warned) = (layout(7, false, 0), layout(7, true, 0));
        assert_eq!(warned.height, plain.height + BANNER_H);
        assert_eq!(warned.list_top, plain.list_top + BANNER_H);
        assert_eq!(warned.list_h, plain.list_h);
    }

    /// 그룹 칸은 폴더가 있는 그룹이 둘 이상일 때만 생긴다.
    #[test]
    fn group_tabs_appear_only_with_two_groups() {
        let with = |n: u8| Model { groups: (1..=n).collect(), ..Model::default() };
        assert_eq!((tab_count(&with(0)), tab_count(&with(1))), (0, 0));
        assert_eq!((tab_count(&with(2)), tab_count(&with(3))), (2, 3));
        // 지금 그룹의 탭이 더 길게 나오고, 둘 다 오른쪽 둥근 모서리가 탭 창 밖으로 넘어가 잘린다.
        let (on, off) = (tab_rect(0, true, 3), tab_rect(0, false, 3));
        assert!(on.origin.x < off.origin.x);
        for r in [on, off] {
            assert!(r.origin.x + r.size.width >= TAB_OUT + TAB_RADIUS);
        }
        // 탭은 검색 줄의 경계 아래에서 시작하고, 탭마다 목록의 한 행 옆에 가운데를 맞춘다.
        const { assert!(TAB_TOP > SEARCH_H) };
        for count in [2, 6] {
            for n in 0..count {
                let row_mid = layout(8, false, count).list_top + ROW * n as f64 + ROW / 2.0;
                let r = tab_rect(n, false, count);
                assert_eq!((TAB_TOP + r.origin.y + r.size.height / 2.0, r.size.height), (row_mid, TAB_H));
            }
        }
        // 결과가 있든 없든 창은 탭이 다 들어갈 높이다. 탭이 여섯을 넘으면 낮아지지만 번호가 들어갈 높이와 간격은 남는다.
        for tabs in 2..=9 {
            for results in [0, 1, 500] {
                let lay = layout(results, false, tabs);
                assert!(TAB_TOP + tabs_height(tabs) <= lay.list_top + lay.list_h + 0.001, "{tabs} {results}");
            }
            let (a, b) = (tab_rect(0, false, tabs), tab_rect(1, false, tabs));
            assert!(a.size.height >= TAB_RADIUS * 2.0 && b.origin.y - (a.origin.y + a.size.height) >= 2.999, "{tabs}");
        }
        assert_eq!(layout(0, false, 0).height, layout(0, false, 1).height);
    }

    #[test]
    fn command_keys_work_in_korean_input() {
        let key = |chars: &str, code: u16| chord_key(chars, code, false);
        let c = |c: char| Some(ChordKey::Char(c));
        // ⌘,(설정 창)는 글자로도, 키 자리로도 알아본다.
        assert_eq!((key(",", 43), key("", 43)), (c(','), c(',')));
        // 한글 두벌식에서 ⌘V: ⌘를 누른 채의 글자는 "v"다.
        assert_eq!((key("v", 9), key("V", 9)), (c('v'), c('v')));
        // 글자가 로마자가 아니거나 비어 있으면 키 자리로 정한다.
        assert_eq!((key("ㅍ", 9), key("ㅊ", 8), key("", 17), key("ㄱ", 15)), (c('v'), c('c'), c('t'), c('r')));
        assert_eq!((key("ㅐ", 31), key("ㅁ", 0)), (c('o'), c('a')));
        // ⌘1~⌘9는 그룹 전환이다. 글자로 오든 키 자리로 오든 같다.
        assert_eq!(key("2", 19), c('2'));
        let by_code: String = [18, 19, 20, 21, 23, 22, 26, 28, 25]
            .iter()
            .filter_map(|code| match key("", *code) {
                Some(ChordKey::Char(c)) => Some(c),
                _ => None,
            })
            .collect();
        assert_eq!(by_code, "123456789");
        // Return과 Tab은 글자가 아니라 키 자리로 안다.
        assert_eq!((key("\r", 36), key("\u{3}", 76)), (Some(ChordKey::Return), Some(ChordKey::Return)));
        assert_eq!((key("\t", 48), key("\u{19}", 48)), (Some(ChordKey::Tab), Some(ChordKey::Tab)));
        // 다른 배열에서 로마자가 오면 자리보다 글자를 따른다.
        assert_eq!(key("k", 9), Some(ChordKey::Char('k')));
        // ⇧를 누르면 문장 부호와 숫자의 글자가 바뀌므로(⌘⇧, 는 "<") 키 자리로 읽는다.
        assert_eq!((chord_key("<", 43, true), chord_key("!", 18, true)), (c(','), c('1')));
        // 조합에 쓰지 않는 키(Delete).
        assert_eq!(key("\u{7f}", 51), None);
        // 키 자리 표의 글자는 모두 조합으로 적을 수 있고 겹치지 않는다.
        let all: Vec<char> = (0..=50).filter_map(ansi_char).collect();
        assert_eq!(all.len(), 47);
        for ch in &all {
            assert!(Chord::parse(&format!("cmd+shift+{ch}")).is_ok(), "{ch}");
            assert_eq!(all.iter().filter(|x| *x == ch).count(), 1, "{ch}");
        }
    }

    /// 조합을 바꾸면 하단 안내와 정렬 표시의 키도 따라 바뀐다.
    #[test]
    fn hints_follow_custom_keys() {
        let mut keys = Keymap::default();
        keys.assign(Action::Open, Chord::plain(ChordKey::Return), None).unwrap();
        keys.assign(Action::Reveal, Chord::parse("cmd+shift+f").unwrap(), None).unwrap();
        let line: Vec<String> = hints_in(0, Lang::Ko, &keys, false)
            .into_iter()
            .chain(hints_in(0, Lang::Ko, &keys, true))
            .map(|h| h.plain())
            .collect();
        assert_eq!(
            line,
            [
                "⌘↩ 넣기",
                "tab 여러 개 고르기",
                "⌘ 더 보기",
                "↩ 열기",
                "⌘⇧F 폴더",
                "⌘C 복사",
                "⌘⇧C 경로 복사",
                "⌘T 정렬",
                "⌘, 설정"
            ]
        );
    }

    #[test]
    fn sizes_read_like_finder() {
        let cases = [(0, "0 B"), (999, "999 B"), (1000, "1.0 KB"), (1_234, "1.2 KB"), (15_600, "16 KB")];
        for (bytes, text) in cases {
            assert_eq!(human_size(bytes), text);
        }
        assert_eq!(human_size(999_600), "1.0 MB");
        assert_eq!(human_size(2_480_000), "2.5 MB");
        assert_eq!(human_size(3_200_000_000), "3.2 GB");
    }

    /// 화면 없이 모델만 채운다.
    fn load(names: &[&str]) {
        MODEL.with(|m| {
            let mut m = m.borrow_mut();
            *m = Model::default();
            m.entries = names
                .iter()
                .map(|n| Entry {
                    path: format!("/t/{n}"),
                    name: n.to_string(),
                    folder: 0,
                    added: None,
                    modified: Some(1),
                    file_id: None,
                })
                .collect();
            rebuild_index(&mut m);
        });
    }

    fn state() -> (usize, Vec<String>, String) {
        MODEL.with(|m| {
            let m = m.borrow();
            let hint = hints(&m).iter().map(Hint::plain).collect::<Vec<_>>().join("   ");
            (m.hl, m.marks.clone(), hint)
        })
    }

    /// 하단 안내는 화면 언어를 따른다.
    #[test]
    fn hints_follow_the_language() {
        let line = |marks, lang| {
            hints_in(marks, lang, &Keymap::default(), false).iter().map(Hint::plain).collect::<Vec<_>>().join("   ")
        };
        assert_eq!(line(0, Lang::Ko), "↩ 넣기   tab 여러 개 고르기   ⌘ 더 보기");
        assert_eq!(line(0, Lang::En), "↩ Insert   tab Select several   ⌘ More");
        assert_eq!(line(2, Lang::Ko), "↩ 2개 넣기   tab ⇧tab 더 고르기   ⌘ 더 보기");
        assert_eq!(line(2, Lang::En), "↩ Insert 2   tab ⇧tab Select more   ⌘ More");
        assert_eq!(line(0, Lang::Ja), "↩ 挿入   tab 複数選択   ⌘ その他");
        assert_eq!(line(2, Lang::Ja), "↩ 2件を挿入   tab ⇧tab さらに選択   ⌘ その他");
    }

    #[test]
    fn tab_marks_and_moves_on() {
        load(&["a.png", "b.log", "c.pdf"]);
        assert!(state().2.starts_with("↩ 넣기   tab 여러 개 고르기"));
        toggle_mark(1);
        toggle_mark(1);
        let (hl, marks, hint) = state();
        assert_eq!((hl, marks), (2, vec!["/t/a.png".to_string(), "/t/b.log".to_string()]));
        assert!(hint.starts_with("↩ 2개 넣기"), "{hint}");
        assert_eq!((is_marked(0), is_marked(1), is_marked(2), is_marked(9)), (true, true, false, false));
        // 마지막 행에서는 표시만 하고 그 자리에 남는다. 다시 누르면 풀린다.
        toggle_mark(1);
        assert_eq!((state().0, state().1.len()), (2, 3));
        toggle_mark(1);
        assert_eq!((state().0, state().1.len()), (2, 2));
        // ⇧Tab은 위로 올라가며 표시한다. 이미 표시한 행은 풀린다.
        toggle_mark(-1);
        toggle_mark(-1);
        assert_eq!((state().0, state().1), (0, vec!["/t/a.png".to_string(), "/t/c.pdf".to_string()]));
        // 표시를 푸는 키는 따로 없다. 그 행에서 Tab을 다시 누른다.
        move_highlight(1);
        move_highlight(1);
        toggle_mark(1);
        assert_eq!(state().1, vec!["/t/a.png".to_string()]);
        // 검색으로 가려져도 표시한 개수는 안내에 남는다.
        MODEL.with(|m| {
            let mut m = m.borrow_mut();
            m.query = "pdf".into();
            refilter(&mut m);
        });
        assert!(state().2.starts_with("↩ 1개 넣기"));
        // ⌘⌫는 검색 필드에 맡긴다. 표시는 건드리지 않는다.
        assert!(!handle_command(sel!(deleteToBeginningOfLine:)));
        assert_eq!(state().1.len(), 1);
        assert!(state().2.ends_with("⌘ 더 보기"), "{}", state().2);
        // ⌘를 누르고 있는 동안에는 나머지 동작의 키가 나오고, 떼면 돌아온다.
        MODEL.with(|m| m.borrow_mut().more = true);
        assert_eq!(state().2, "⌘↩ 열기   ⌘R 폴더   ⌘C 복사   ⌘⇧C 경로 복사   ⌘T 정렬   ⌘, 설정");
        MODEL.with(|m| m.borrow_mut().more = false);
        assert!(state().2.starts_with("↩ 1개 넣기"));
    }
}
