//! 전역 단축키. Carbon `RegisterEventHotKey`는 손쉬운 사용·입력 모니터링 권한 없이 동작한다.

use recentify_core::hotkey::{Hotkey, Key};
use std::ffi::c_void;
use std::sync::{Mutex, OnceLock};

#[repr(C)]
struct EventTypeSpec {
    class: u32,
    kind: u32,
}

#[repr(C)]
#[derive(Clone, Copy)]
struct EventHotKeyID {
    signature: u32,
    id: u32,
}

type Handler = extern "C" fn(*mut c_void, *mut c_void, *mut c_void) -> i32;

#[link(name = "Carbon", kind = "framework")]
extern "C" {
    fn GetApplicationEventTarget() -> *mut c_void;
    fn InstallEventHandler(
        target: *mut c_void,
        handler: Handler,
        count: u32,
        types: *const EventTypeSpec,
        user: *mut c_void,
        out: *mut *mut c_void,
    ) -> i32;
    fn RegisterEventHotKey(
        code: u32,
        modifiers: u32,
        id: EventHotKeyID,
        target: *mut c_void,
        options: u32,
        out: *mut *mut c_void,
    ) -> i32;
    fn UnregisterEventHotKey(hotkey: *mut c_void) -> i32;
}

const EVENT_CLASS_KEYBOARD: u32 = u32::from_be_bytes(*b"keyb");
const EVENT_HOTKEY_PRESSED: u32 = 5;
const CMD: u32 = 0x0100;
const SHIFT: u32 = 0x0200;
const OPTION: u32 = 0x0800;
const CONTROL: u32 = 0x1000;

/// 설정의 단축키를 Carbon의 (가상 키 코드, 조합 키)로 바꾼다. 키 코드는 자판 위치(ANSI 배열) 기준이다.
pub fn codes(h: &Hotkey) -> Option<(u32, u32)> {
    let code = match h.key {
        Key::Space => 49,
        Key::Tab => 48,
        Key::Escape => 53,
        Key::Char(c) => match c {
            'a' => 0,
            's' => 1,
            'd' => 2,
            'f' => 3,
            'h' => 4,
            'g' => 5,
            'z' => 6,
            'x' => 7,
            'c' => 8,
            'v' => 9,
            'b' => 11,
            'q' => 12,
            'w' => 13,
            'e' => 14,
            'r' => 15,
            'y' => 16,
            't' => 17,
            '1' => 18,
            '2' => 19,
            '3' => 20,
            '4' => 21,
            '6' => 22,
            '5' => 23,
            '9' => 25,
            '7' => 26,
            '8' => 28,
            '0' => 29,
            'o' => 31,
            'u' => 32,
            'i' => 34,
            'p' => 35,
            'l' => 37,
            'j' => 38,
            'k' => 40,
            'n' => 45,
            'm' => 46,
            '`' => 50,
            _ => return None,
        },
    };
    let mut modifiers = 0;
    for (on, bit) in [(h.cmd, CMD), (h.shift, SHIFT), (h.alt, OPTION), (h.ctrl, CONTROL)] {
        if on {
            modifiers |= bit;
        }
    }
    Some((code, modifiers))
}

/// 가상 키 코드가 단축키로 받는 키 가운데 무엇인지. 설정 창에서 누른 키를 읽을 때 쓴다.
pub fn key_for_code(code: u16) -> Option<Key> {
    let keys = ('a'..='z').chain('0'..='9').chain(['`']).map(Key::Char).chain([Key::Space, Key::Tab, Key::Escape]);
    keys.into_iter().find(|&key| {
        let h = Hotkey { ctrl: false, alt: false, cmd: true, shift: false, key };
        codes(&h).is_some_and(|(c, _)| c == code as u32)
    })
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum BindError {
    /// 이 자판 배열에 없는 키다.
    NoKey,
    /// 시스템이 등록을 거부했다(OSStatus). 다른 앱이 쓰고 있을 수 있다.
    Status(i32),
}

/// 이 실행의 단축키 상태. 설정을 바꿔도 다시 등록하기 전까지는 `hotkey`가 쓰인다.
struct State {
    hotkey: Option<Hotkey>,
    /// 등록 핸들(포인터). 0이면 등록되어 있지 않다(등록 전이거나 잠시 해제함).
    handle: usize,
}

static CALLBACK: OnceLock<fn()> = OnceLock::new();
static HANDLER: OnceLock<i32> = OnceLock::new();
static STATE: Mutex<State> = Mutex::new(State { hotkey: None, handle: 0 });

extern "C" fn on_hotkey(_next: *mut c_void, _event: *mut c_void, _user: *mut c_void) -> i32 {
    if let Some(f) = CALLBACK.get() {
        f();
    }
    0
}

fn register_raw(h: &Hotkey) -> Result<usize, BindError> {
    let (code, modifiers) = codes(h).ok_or(BindError::NoKey)?;
    // 시험용: RECENTIFY_FAIL_HOTKEY에 적은 조합은 시스템이 거부한 것처럼 다룬다(등록 실패 안내를 확인할 때만 쓴다).
    if std::env::var("RECENTIFY_FAIL_HOTKEY").is_ok_and(|v| Hotkey::parse(&v).as_ref() == Ok(h)) {
        return Err(BindError::Status(-9878));
    }
    unsafe {
        let mut handle = std::ptr::null_mut();
        let id = EventHotKeyID { signature: u32::from_be_bytes(*b"RFCA"), id: 1 };
        match RegisterEventHotKey(code, modifiers, id, GetApplicationEventTarget(), 0, &mut handle) {
            0 => Ok(handle as usize),
            st => Err(BindError::Status(st)),
        }
    }
}

fn unregister_raw(handle: usize) {
    if handle != 0 {
        unsafe { UnregisterEventHotKey(handle as *mut c_void) };
    }
}

/// 처음 한 번: 단축키 이벤트를 받을 준비를 하고 `h`를 등록한다.
pub fn start(h: Hotkey, callback: fn()) -> Result<(), BindError> {
    let _ = CALLBACK.set(callback);
    let st = *HANDLER.get_or_init(|| unsafe {
        let spec = EventTypeSpec { class: EVENT_CLASS_KEYBOARD, kind: EVENT_HOTKEY_PRESSED };
        InstallEventHandler(
            GetApplicationEventTarget(),
            on_hotkey,
            1,
            &spec,
            std::ptr::null_mut(),
            std::ptr::null_mut(),
        )
    });
    if st != 0 {
        return Err(BindError::Status(st));
    }
    bind(h)
}

/// 단축키를 `h`로 바꿔 등록한다. 실패하면 이전 조합을 다시 등록해 둔다.
pub fn bind(h: Hotkey) -> Result<(), BindError> {
    let mut state = STATE.lock().unwrap();
    unregister_raw(std::mem::take(&mut state.handle));
    match register_raw(&h) {
        Ok(handle) => {
            state.handle = handle;
            state.hotkey = Some(h);
            Ok(())
        }
        Err(e) => {
            if let Some(old) = state.hotkey {
                state.handle = register_raw(&old).unwrap_or(0);
            }
            Err(e)
        }
    }
}

/// 단축키를 잠시 해제한다. 설정 창에서 새 조합을 누르는 동안 팝업이 뜨지 않게 한다.
pub fn suspend() {
    let mut state = STATE.lock().unwrap();
    unregister_raw(std::mem::take(&mut state.handle));
}

/// `suspend`로 해제한 단축키를 다시 등록한다.
pub fn resume() {
    let mut state = STATE.lock().unwrap();
    if state.handle == 0 {
        if let Some(h) = state.hotkey {
            state.handle = register_raw(&h).unwrap_or(0);
        }
    }
}

/// 이 실행이 등록한 단축키. 등록 전이면 None.
pub fn active() -> Option<Hotkey> {
    STATE.lock().unwrap().hotkey
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn hotkeys_map_to_carbon_codes() {
        assert_eq!(codes(&Hotkey::default()), Some((15, 0x0800))); // ⌥R
        assert_eq!(codes(&Hotkey::parse("cmd+shift+u").unwrap()), Some((0x20, 0x0300)));
        assert_eq!(codes(&Hotkey::parse("cmd+e").unwrap()), Some((14, 0x0100)));
        assert_eq!(codes(&Hotkey::parse("ctrl+alt+space").unwrap()), Some((49, 0x1800)));
        // 받아들이는 글자와 숫자는 모두 키 코드가 있고 서로 겹치지 않는다.
        let mut seen = std::collections::HashSet::new();
        for c in ('a'..='z').chain('0'..='9').chain(['`']) {
            let (code, _) = codes(&Hotkey::parse(&format!("cmd+{c}")).unwrap()).unwrap_or_else(|| panic!("{c}"));
            assert!(seen.insert(code), "{c}");
        }
    }

    /// 설정 창에서 누른 키의 코드는 설정에 적는 키로 되돌아간다.
    #[test]
    fn key_codes_map_back_to_keys() {
        assert_eq!(key_for_code(2), Some(Key::Char('d')));
        assert_eq!(key_for_code(49), Some(Key::Space));
        assert_eq!(key_for_code(53), Some(Key::Escape));
        assert_eq!(key_for_code(36), None); // Return은 단축키로 받지 않는다
        for c in ('a'..='z').chain('0'..='9').chain(['`']) {
            let (code, _) = codes(&Hotkey::parse(&format!("cmd+{c}")).unwrap()).unwrap();
            assert_eq!(key_for_code(code as u16), Some(Key::Char(c)));
        }
    }
}
