//! 단축키 창. 팝업 안에서 쓰는 키를 보여 주고, 바꾸고, 기본값으로 되돌린다.
//! 설정 창의 단추로 연다. 열 때 만들고 닫으면 내린다. 바꾼 내용은 바로 설정 파일에 저장한다.

use crate::settings;
use block2::RcBlock;
use objc2::rc::Retained;
use objc2::runtime::{AnyObject, ProtocolObject};
use objc2::{define_class, msg_send, sel, MainThreadMarker, MainThreadOnly, Message};
use objc2_app_kit::{
    NSApplication, NSBackingStoreType, NSButton, NSColor, NSEvent, NSEventMask, NSEventModifierFlags, NSFont,
    NSGridCellPlacement, NSGridRowAlignment, NSGridView, NSTextField, NSView, NSWindow, NSWindowDelegate,
    NSWindowStyleMask,
};
use objc2_foundation::{NSArray, NSNotification, NSObject, NSObjectProtocol, NSPoint, NSRect, NSSize, NSString};
use recentify_core::hotkey::Hotkey;
use recentify_core::keys::{Action, Chord};
use recentify_core::lang::{current, tr, Lang};
use std::cell::RefCell;
use std::ptr::NonNull;

const MARGIN: f64 = 20.0;
const BUTTON_W: f64 = 170.0;
const NOTE_W: f64 = 360.0;

/// 조합을 바꿀 수 있는 줄: 팝업을 여는 전역 단축키, 또는 팝업 안의 동작.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Slot {
    Hotkey,
    Key(Action),
}

struct Ui {
    window: Retained<NSWindow>,
    content: Retained<NSView>,
    monitor: Option<Retained<AnyObject>>,
    /// 동작마다의 단추. `Action::ALL`과 같은 순서다.
    buttons: Vec<Retained<NSButton>>,
    /// 맨 위 ‘팝업 열기’의 단추.
    hotkey: Retained<NSButton>,
    note: Retained<NSTextField>,
    reset: Retained<NSButton>,
    /// 새 조합을 기다리는 줄.
    recording: Option<Slot>,
}

thread_local! {
    static UI: RefCell<Option<Ui>> = const { RefCell::new(None) };
    static TARGET: RefCell<Option<Retained<Target>>> = const { RefCell::new(None) };
    /// 닫히는 중인 창. 닫기 처리가 끝난 다음 차례에 내린다.
    static CLOSING: RefCell<Vec<Ui>> = const { RefCell::new(Vec::new()) };
}

define_class!(
    #[unsafe(super(NSObject))]
    #[thread_kind = MainThreadOnly]
    #[name = "RecentifyKeysTarget"]
    struct Target;

    unsafe impl NSObjectProtocol for Target {}

    unsafe impl NSWindowDelegate for Target {
        #[unsafe(method(windowWillClose:))]
        fn window_will_close(&self, _n: &NSNotification) {
            closed();
        }

        #[unsafe(method(windowDidResignKey:))]
        fn window_did_resign_key(&self, _n: &NSNotification) {
            // 창을 벗어나면 바꾸지 않고 끝낸다.
            stop_recording(None);
        }

        #[unsafe(method(windowDidBecomeKey:))]
        fn window_did_become_key(&self, _n: &NSNotification) {
            // 설정 창에서 전역 단축키를 바꾸고 돌아왔을 수 있다.
            refresh();
        }
    }

    impl Target {
        #[unsafe(method(recordHotkey:))]
        fn record_hotkey(&self, _sender: Option<&AnyObject>) {
            toggle_recording(Slot::Hotkey);
        }

        #[unsafe(method(recordKey:))]
        fn record_key(&self, sender: &NSButton) {
            if let Some(action) = Action::ALL.get(sender.tag() as usize) {
                toggle_recording(Slot::Key(*action));
            }
        }

        #[unsafe(method(resetKeys:))]
        fn reset_keys(&self, _sender: Option<&AnyObject>) {
            stop_recording(None);
            reset();
        }
    }
);

fn target(mtm: MainThreadMarker) -> Retained<Target> {
    TARGET.with(|t| t.borrow_mut().get_or_insert_with(|| unsafe { msg_send![Target::alloc(mtm), init] }).clone())
}

fn as_view(x: &impl AsRef<NSView>) -> Retained<NSView> {
    x.as_ref().retain()
}

fn label(mtm: MainThreadMarker, text: &str) -> Retained<NSTextField> {
    NSTextField::labelWithString(&NSString::from_str(text), mtm)
}

fn idle_note() -> &'static str {
    tr(
        "단추를 누른 뒤 새 조합을 누르면 바로 바뀝니다. 다른 동작이 쓰는 조합을 누르면 둘을 맞바꿉니다.",
        "Click a button, then press the new combination. It applies right away. If another action uses it, the two are swapped.",
        "ボタンをクリックしてから新しい組み合わせを押すと、すぐに変わります。ほかの動作が使っている組み合わせを押すと、2つを入れ替えます。",
    )
}

/// 단축키 창을 연다. 이미 열려 있으면 앞으로 가져온다. `activate`가 false면 포커스를 가져오지 않는다(화면 확인용).
pub fn show(mtm: MainThreadMarker, activate: bool) {
    if UI.with(|u| u.borrow().is_none()) {
        build(mtm);
    }
    refresh();
    let Some(window) = UI.with(|u| u.borrow().as_ref().map(|ui| ui.window.clone())) else { return };
    if activate {
        #[allow(deprecated)]
        NSApplication::sharedApplication(mtm).activateIgnoringOtherApps(true);
        window.makeKeyAndOrderFront(None);
    } else {
        window.orderFrontRegardless();
    }
}

/// 열려 있으면 닫는다. 언어를 바꿔 창의 글자를 새로 만들어야 할 때 쓴다.
pub fn close() {
    if let Some(window) = UI.with(|u| u.borrow().as_ref().map(|ui| ui.window.clone())) {
        window.close();
    }
}

fn build(mtm: MainThreadMarker) {
    let t = target(mtm);
    let window = unsafe {
        NSWindow::initWithContentRect_styleMask_backing_defer(
            NSWindow::alloc(mtm),
            NSRect::new(NSPoint::new(0.0, 0.0), NSSize::new(420.0, 480.0)),
            NSWindowStyleMask::Titled | NSWindowStyleMask::Closable,
            NSBackingStoreType::Buffered,
            false,
        )
    };
    unsafe { window.setReleasedWhenClosed(false) };
    window.setTitle(&NSString::from_str(tr("Recentify 단축키", "Recentify Shortcuts", "Recentify ショートカット")));
    window.setDelegate(Some(ProtocolObject::from_ref(&*t)));

    let lang = current();
    let small = NSFont::systemFontOfSize(NSFont::smallSystemFontSize());
    let secondary = |text: &str| {
        let l = label(mtm, text);
        l.setTextColor(Some(&NSColor::secondaryLabelColor()));
        l
    };
    let caption = |text: &str| {
        let l = secondary(text);
        l.setFont(Some(&small));
        l
    };
    let empty = || objc2_app_kit::NSGridCell::emptyContentView(mtm);

    // 맨 위: 팝업을 여는 전역 단축키. 그 아래에 팝업 안에서 쓰는 키.
    let mut rows: Vec<[Retained<NSView>; 2]> = Vec::new();
    let hotkey =
        unsafe { NSButton::buttonWithTitle_target_action(&NSString::new(), Some(&t), Some(sel!(recordHotkey:)), mtm) };
    hotkey.widthAnchor().constraintEqualToConstant(BUTTON_W).setActive(true);
    rows.push([as_view(&label(mtm, tr("팝업 열기", "Open the popup", "ポップアップを開く"))), as_view(&hotkey)]);
    rows.push([
        empty(),
        as_view(&caption(tr(
            "어느 앱에서든 이 조합은 Recentify가 먼저 받습니다.",
            "Recentify receives this combination before any other app.",
            "どのアプリでも、この組み合わせはRecentifyが先に受け取ります。",
        ))),
    ]);
    let popup_at = rows.len();
    rows.push([empty(), as_view(&caption(tr("팝업에서 쓰는 키", "Keys in the popup", "ポップアップで使うキー")))]);
    let mut buttons = Vec::new();
    for (n, action) in Action::ALL.into_iter().enumerate() {
        let b =
            unsafe { NSButton::buttonWithTitle_target_action(&NSString::new(), Some(&t), Some(sel!(recordKey:)), mtm) };
        b.setTag(n as isize);
        b.widthAnchor().constraintEqualToConstant(BUTTON_W).setActive(true);
        rows.push([as_view(&label(mtm, action.title(lang))), as_view(&b)]);
        buttons.push(b);
    }
    let fixed_at = rows.len();
    rows.push([empty(), as_view(&caption(tr("바꿀 수 없는 키", "Fixed keys", "変更できないキー")))]);
    for (name, keys) in [
        (tr("위아래로 이동", "Move up and down", "上下に移動"), "↑   ↓"),
        (
            tr("폴더 그룹 바꾸기", "Switch folder group", "フォルダグループを切り替え"),
            tr("⌘1 ~ ⌘9", "⌘1 – ⌘9", "⌘1 〜 ⌘9"),
        ),
        (tr("닫기", "Close", "閉じる"), "esc"),
    ] {
        rows.push([as_view(&label(mtm, name)), as_view(&secondary(keys))]);
    }

    let note = NSTextField::wrappingLabelWithString(&NSString::from_str(idle_note()), mtm);
    note.setFont(Some(&small));
    note.setTextColor(Some(&NSColor::secondaryLabelColor()));
    note.setSelectable(false);
    note.setPreferredMaxLayoutWidth(NOTE_W);
    let reset = unsafe {
        NSButton::buttonWithTitle_target_action(
            &NSString::from_str(tr("기본값으로 되돌리기", "Restore Defaults", "デフォルトに戻す")),
            Some(&t),
            Some(sel!(resetKeys:)),
            mtm,
        )
    };

    let cells: Vec<Retained<NSArray<NSView>>> = rows.iter().map(|r| NSArray::from_retained_slice(r)).collect();
    let grid = NSGridView::gridViewWithViews(&NSArray::from_retained_slice(&cells), mtm);
    grid.setRowSpacing(6.0);
    grid.setColumnSpacing(14.0);
    grid.setRowAlignment(NSGridRowAlignment::FirstBaseline);
    grid.columnAtIndex(0).setXPlacement(NSGridCellPlacement::Trailing);
    grid.rowAtIndex(popup_at as isize).setTopPadding(14.0);
    grid.rowAtIndex(fixed_at as isize).setTopPadding(14.0);

    let content =
        NSView::initWithFrame(NSView::alloc(mtm), NSRect::new(NSPoint::new(0.0, 0.0), NSSize::new(420.0, 480.0)));
    for v in [as_view(&grid), as_view(&note), as_view(&reset)] {
        v.setTranslatesAutoresizingMaskIntoConstraints(false);
        content.addSubview(&v);
    }
    grid.topAnchor().constraintEqualToAnchor_constant(&content.topAnchor(), MARGIN).setActive(true);
    grid.leadingAnchor().constraintEqualToAnchor_constant(&content.leadingAnchor(), MARGIN).setActive(true);
    content
        .trailingAnchor()
        .constraintGreaterThanOrEqualToAnchor_constant(&grid.trailingAnchor(), MARGIN)
        .setActive(true);
    note.topAnchor().constraintEqualToAnchor_constant(&grid.bottomAnchor(), 16.0).setActive(true);
    note.leadingAnchor().constraintEqualToAnchor_constant(&content.leadingAnchor(), MARGIN).setActive(true);
    note.widthAnchor().constraintEqualToConstant(NOTE_W).setActive(true);
    content
        .trailingAnchor()
        .constraintGreaterThanOrEqualToAnchor_constant(&note.trailingAnchor(), MARGIN)
        .setActive(true);
    reset.topAnchor().constraintEqualToAnchor_constant(&note.bottomAnchor(), 14.0).setActive(true);
    reset.leadingAnchor().constraintEqualToAnchor_constant(&content.leadingAnchor(), MARGIN).setActive(true);
    content.bottomAnchor().constraintEqualToAnchor_constant(&reset.bottomAnchor(), MARGIN).setActive(true);
    window.setContentView(Some(&content));

    // 창에 온 키 입력을 먼저 본다: 새 조합을 받을 때와 ⌘W.
    let block = RcBlock::new(move |event: NonNull<NSEvent>| -> *mut NSEvent {
        if on_key(unsafe { event.as_ref() }) {
            std::ptr::null_mut()
        } else {
            event.as_ptr()
        }
    });
    let monitor = unsafe { NSEvent::addLocalMonitorForEventsMatchingMask_handler(NSEventMask::KeyDown, &block) };

    UI.with(|u| {
        *u.borrow_mut() =
            Some(Ui { window: window.clone(), content, monitor, buttons, hotkey, note, reset, recording: None })
    });
    refresh();
    window.center();
}

/// 설정 파일을 읽어 단추의 글자를 맞추고 창 크기를 내용에 맞춘다.
fn refresh() {
    let loaded = settings::load();
    let usable = loaded.error.is_none();
    UI.with(|u| {
        let u = u.borrow();
        let Some(ui) = u.as_ref() else { return };
        for (action, button) in Action::ALL.into_iter().zip(&ui.buttons) {
            if ui.recording != Some(Slot::Key(action)) {
                button.setTitle(&NSString::from_str(&loaded.config.keys.get(action).label()));
            }
            button.setEnabled(usable);
        }
        if ui.recording != Some(Slot::Hotkey) {
            let hotkey =
                crate::hotkey::active().map(|h| h.label()).unwrap_or_else(|| tr("없음", "None", "なし").into());
            ui.hotkey.setTitle(&NSString::from_str(&hotkey));
        }
        ui.hotkey.setEnabled(usable);
        let hotkey_default = crate::hotkey::active().unwrap_or(loaded.config.hotkey) == Hotkey::default();
        ui.reset.setEnabled(usable && !(loaded.config.keys.is_default() && hotkey_default));
        if let Some(error) = &loaded.error {
            ui.note.setStringValue(&NSString::from_str(error));
        }
        ui.content.layoutSubtreeIfNeeded();
        let size = ui.content.fittingSize();
        let old = ui.window.frame();
        let new = ui.window.frameRectForContentRect(NSRect::new(NSPoint::new(0.0, 0.0), size));
        let origin = NSPoint::new(old.origin.x, old.origin.y + old.size.height - new.size.height);
        ui.window.setFrame_display(NSRect::new(origin, new.size), true);
    });
}

/// 안내 글을 바꾼다. 단축키를 등록하지 못해 이 창을 열었을 때 그 사정을 적는 데도 쓴다.
pub fn set_note(text: &str) {
    UI.with(|u| {
        if let Some(ui) = u.borrow().as_ref() {
            ui.note.setStringValue(&NSString::from_str(text));
        }
    });
}

fn toggle_recording(slot: Slot) {
    let was = UI.with(|u| u.borrow().as_ref().and_then(|ui| ui.recording));
    stop_recording(None);
    if was == Some(slot) {
        return;
    }
    // 누르는 동안 전역 단축키가 팝업을 띄우지 않게 잠시 해제한다. 그 조합을 누르면 쓸 수 없다고 알린다.
    crate::hotkey::suspend();
    UI.with(|u| {
        if let Some(ui) = u.borrow_mut().as_mut() {
            ui.recording = Some(slot);
            let button = match slot {
                Slot::Hotkey => Some(&ui.hotkey),
                Slot::Key(action) => Action::ALL.iter().position(|a| *a == action).map(|n| &ui.buttons[n]),
            };
            if let Some(button) = button {
                button.setTitle(&NSString::from_str(tr(
                    "새 조합을 누르세요",
                    "Press a new combination",
                    "新しい組み合わせを押してください",
                )));
            }
            ui.note.setStringValue(&NSString::from_str(match slot {
                Slot::Hotkey => tr(
                    "⌘, ⌥, ⌃ 가운데 하나와 글자·숫자·Space·Tab을 함께 누릅니다. Esc는 취소입니다.",
                    "Hold ⌘, ⌥ or ⌃ and press a letter, digit, Space or Tab. Esc cancels.",
                    "⌘、⌥、⌃ のいずれかと、文字・数字・Space・Tab を一緒に押します。Esc でキャンセルします。",
                ),
                Slot::Key(_) => tr(
                    "⌘와 함께 글자, 숫자, 문장 부호, ↩, tab 가운데 하나를 누릅니다. ↩와 tab은 ⌘ 없이도 됩니다. Esc는 취소입니다.",
                    "Hold ⌘ and press a letter, digit, punctuation key, ↩ or tab. ↩ and tab also work without ⌘. Esc cancels.",
                    "⌘ を押しながら、文字・数字・記号・↩・tab のいずれかを押します。↩ と tab は ⌘ なしでも使えます。Esc でキャンセルします。",
                ),
            }));
        }
    });
}

/// 조합 받기를 끝낸다. `message`가 없으면 평소 설명 글로 돌아간다.
fn stop_recording(message: Option<&str>) {
    let was = UI.with(|u| u.borrow_mut().as_mut().and_then(|ui| ui.recording.take()));
    if was.is_none() {
        if let Some(m) = message {
            set_note(m);
        }
        return;
    }
    crate::hotkey::resume();
    set_note(message.unwrap_or(idle_note()));
    refresh();
}

/// 동작에 새 조합을 주고 저장한다. 사용자에게 보일 결과 문구를 돌려준다. 실패면 Err(이유).
pub fn assign(action: Action, chord: Chord) -> Result<Option<String>, String> {
    let lang = current();
    // 쓸 수 없는 조합이면 설정 파일을 건드리지 않는다.
    let loaded = settings::load();
    if let Some(error) = loaded.error {
        return Err(error);
    }
    let hotkey = crate::hotkey::active().unwrap_or(loaded.config.hotkey);
    let mut keys = loaded.config.keys.clone();
    let swapped = keys.assign(action, chord, Some(&hotkey)).map_err(|e| e.message(lang).to_string())?;
    settings::edit(|c| c.keys = keys)?;
    match swapped {
        None => Ok(None),
        Some(other) => {
            let name = other.title(lang);
            Ok(Some(match lang {
                Lang::Ko => format!("‘{name}’의 조합과 맞바꿨습니다."),
                Lang::En => format!("Swapped with “{name}”."),
                Lang::Ja => format!("「{name}」と入れ替えました。"),
            }))
        }
    }
}

/// 팝업을 여는 조합을 바꾼다. 팝업 안의 동작이 쓰는 조합이면 받지 않는다
/// (전역 단축키가 먼저 받으므로 그 동작을 팝업에서 쓸 수 없게 된다).
pub fn assign_hotkey(h: Hotkey) -> Result<(), String> {
    let loaded = settings::load();
    if let Some(error) = loaded.error {
        return Err(error);
    }
    if let Some(action) = loaded.config.keys.action_for_hotkey(&h) {
        let (lang, key) = (current(), h.label());
        let name = action.title(lang);
        return Err(match lang {
            Lang::Ko => format!("이 조합({key})은 팝업 안의 ‘{name}’에 쓰고 있습니다. 다른 조합을 누르세요."),
            Lang::En => format!("{key} is used inside the popup for “{name}”. Press another combination."),
            Lang::Ja => format!("{key} はポップアップ内の「{name}」で使っています。別の組み合わせを押してください。"),
        });
    }
    crate::prefs::bind_and_save(h)
}

/// 모든 조합을 기본값으로 되돌린다: 팝업 안의 아홉 동작, 그다음 팝업을 여는 키.
/// 여는 키의 기본 조합을 등록하지 못하면 여는 키만 이전 조합으로 남고 그 이유를 보여 준다.
pub fn reset() {
    let keys = settings::edit(|c| c.keys.reset());
    let hotkey = match (&keys, crate::hotkey::active()) {
        (Ok(()), Some(now)) if now != Hotkey::default() => crate::prefs::bind_and_save(Hotkey::default()),
        (Ok(()), None) => crate::prefs::bind_and_save(Hotkey::default()),
        _ => Ok(()),
    };
    match keys.and(hotkey) {
        Ok(()) => set_note(idle_note()),
        Err(message) => set_note(&message),
    }
    if std::env::var_os("RECENTIFY_TRACE").is_some() {
        eprintln!("keys reset");
    }
    refresh();
}

/// 단축키 창에 온 키 입력. 처리했으면 true(창에는 전달하지 않는다).
fn on_key(event: &NSEvent) -> bool {
    let Some((window, recording)) = UI.with(|u| u.borrow().as_ref().map(|ui| (ui.window.clone(), ui.recording))) else {
        return false;
    };
    if event.windowNumber() != window.windowNumber() {
        return false;
    }
    let flags = event.modifierFlags();
    let (cmd, alt, ctrl, shift) = (
        flags.contains(NSEventModifierFlags::Command),
        flags.contains(NSEventModifierFlags::Option),
        flags.contains(NSEventModifierFlags::Control),
        flags.contains(NSEventModifierFlags::Shift),
    );
    let code = event.keyCode();
    let Some(slot) = recording else {
        // 메뉴가 없는 앱이라 ⌘W를 직접 처리한다.
        if cmd && !alt && !ctrl && code == 13 {
            window.performClose(None);
            return true;
        }
        return false;
    };
    if code == 53 && !(cmd || alt || ctrl) {
        stop_recording(None);
        return true;
    }
    let action = match slot {
        Slot::Key(action) => action,
        Slot::Hotkey => {
            match crate::prefs::recorded(code, cmd, alt, ctrl, shift) {
                // 쓸 수 없는 조합이면 이유를 알리고 계속 기다린다.
                Err(why) => set_note(why),
                Ok(h) => match assign_hotkey(h) {
                    Ok(()) => stop_recording(None),
                    // 팝업 안의 키와 겹치면 계속 기다리고, 등록이나 저장에 실패했으면 끝낸다.
                    Err(why) if settings::load().config.keys.action_for_hotkey(&h).is_some() => set_note(&why),
                    Err(why) => stop_recording(Some(&why)),
                },
            }
            return true;
        }
    };
    let chars = event.characters().map(|s| s.to_string()).unwrap_or_default();
    let Some(key) = crate::popup::chord_key(&chars, code, shift) else {
        set_note(tr("이 키는 쓸 수 없습니다.", "This key cannot be used.", "このキーは使えません。"));
        return true;
    };
    let chord = Chord { ctrl, alt, cmd, shift, key };
    match assign(action, chord) {
        // 쓸 수 없는 조합이면 이유를 알리고 계속 기다린다.
        Err(why) => set_note(&why),
        Ok(message) => {
            if std::env::var_os("RECENTIFY_TRACE").is_some() {
                eprintln!("key {}={}", action.id(), chord.name());
            }
            stop_recording(message.as_deref());
        }
    }
    true
}

fn closed() {
    stop_recording(None);
    let Some(ui) = UI.with(|u| u.borrow_mut().take()) else { return };
    if let Some(monitor) = &ui.monitor {
        unsafe { NSEvent::removeMonitor(monitor) };
    }
    ui.window.setDelegate(None);
    // 닫기 처리가 끝나기 전에 창을 놓으면 안 되므로 다음 차례에 놓는다.
    CLOSING.with(|c| c.borrow_mut().push(ui));
    crate::after_ms(0, Box::new(|| CLOSING.with(|c| c.borrow_mut().clear())));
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

/// 확인용(`RECENTIFY_PREVIEW_KEYS`): 쉼표로 나눈 단계를 차례로 한다.
/// `set:<동작>=<조합>`과 `hotkey:<조합>`은 단추를 누르고 그 조합을 누른 것과 같은 경로로 바꾸고, `reset`은 되돌리기 단추와 같다.
pub fn preview(steps: &str) {
    for step in steps.split(',').map(str::trim) {
        if step == "reset" {
            reset();
        } else if let Some(combo) = step.strip_prefix("hotkey:") {
            let result = Hotkey::parse(combo).and_then(assign_hotkey);
            eprintln!("hotkey {combo} -> {result:?}");
            set_note(result.as_ref().err().map_or(idle_note(), |e| e.as_str()));
            refresh();
        } else if let Some((id, chord)) = step.strip_prefix("set:").and_then(|s| s.split_once('=')) {
            let result = match (Action::from_id(id), Chord::parse(chord)) {
                (Some(action), Ok(chord)) => assign(action, chord),
                _ => Err(format!("bad step: {step}")),
            };
            eprintln!("set {id}={chord} -> {result:?}");
            match result {
                Ok(message) => set_note(message.as_deref().unwrap_or(idle_note())),
                Err(why) => set_note(&why),
            }
            refresh();
        }
    }
}
