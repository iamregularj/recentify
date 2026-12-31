//! 고른 파일을 호출한 앱에 넣는다(붙여넣기 방식).
//! 클립보드에 파일 주소와 경로 글자를 넣고 호출한 앱에 ⌘V를 보낸 뒤, 원래 클립보드 내용을 되돌린다.

use objc2::rc::Retained;
use objc2_app_kit::{NSPasteboard, NSPasteboardItem, NSPasteboardTypeFileURL, NSPasteboardTypeString};
use objc2_foundation::{NSArray, NSData, NSString};
use std::ffi::c_void;

#[link(name = "ApplicationServices", kind = "framework")]
extern "C" {
    fn AXIsProcessTrusted() -> bool;
    fn AXIsProcessTrustedWithOptions(options: *const objc2::runtime::AnyObject) -> bool;
    fn CGEventCreateKeyboardEvent(source: *const c_void, keycode: u16, down: bool) -> *mut c_void;
    fn CGEventSetFlags(event: *mut c_void, flags: u64);
    fn CGEventPostToPid(pid: i32, event: *mut c_void);
    fn CFRelease(obj: *const c_void);
}

const KEY_V: u16 = 9;
const FLAG_COMMAND: u64 = 0x0010_0000;
/// 클립보드 관리 앱이 기록하지 않도록 하는 표시(nspasteboard.org).
const TRANSIENT_TYPE: &str = "org.nspasteboard.TransientType";

/// ⌘V를 보낼 권한(손쉬운 사용)이 있는지.
pub fn can_post_keys() -> bool {
    unsafe { AXIsProcessTrusted() }
}

/// macOS에 손쉬운 사용 권한을 요청한다. 권한이 없으면 시스템이 안내 창을 띄우고, 시스템 설정의
/// 손쉬운 사용 목록에 이 앱을 올린다(사용자는 스위치만 켜면 된다). 권한을 대신 켜지는 않는다.
pub fn request_access() -> bool {
    let key = objc2_foundation::NSString::from_str("AXTrustedCheckOptionPrompt");
    let yes = objc2_foundation::NSNumber::new_bool(true);
    let options = objc2_foundation::NSDictionary::from_slices(&[&*key], &[&*yes]);
    unsafe { AXIsProcessTrustedWithOptions(Retained::as_ptr(&options).cast()) }
}

/// 처음 실행할 때 한 번만 권한을 요청한다. 권한이 이미 있거나 전에 요청한 적이 있으면 아무것도 하지 않는다.
/// 요청했다는 표시는 설정 파일이 아니라 앱의 기본값 저장소에 둔다(사용자가 정하는 값이 아니므로).
pub fn request_access_once() {
    if can_post_keys() {
        return;
    }
    let key = NSString::from_str("accessPrompted");
    unsafe {
        let defaults: Retained<objc2::runtime::AnyObject> =
            objc2::msg_send![objc2::class!(NSUserDefaults), standardUserDefaults];
        let asked: bool = objc2::msg_send![&*defaults, boolForKey: &*key];
        if asked {
            return;
        }
        let _: () = objc2::msg_send![&*defaults, setBool: true, forKey: &*key];
    }
    request_access();
}

/// 되돌리기용 클립보드 사본. 항목마다 형식과 데이터를 그대로 담는다.
pub struct Saved {
    items: Vec<Vec<(Retained<NSString>, Retained<NSData>)>>,
}

fn save(pb: &NSPasteboard) -> Saved {
    let mut items = Vec::new();
    if let Some(list) = pb.pasteboardItems() {
        for item in list.iter() {
            let mut pairs = Vec::new();
            for ty in item.types().iter() {
                if let Some(data) = item.dataForType(&ty) {
                    pairs.push((ty.clone(), data));
                }
            }
            items.push(pairs);
        }
    }
    Saved { items }
}

fn restore(pb: &NSPasteboard, saved: &Saved) {
    pb.clearContents();
    let mut objs = Vec::new();
    for pairs in &saved.items {
        let item = NSPasteboardItem::new();
        for (ty, data) in pairs {
            item.setData_forType(data, ty);
        }
        objs.push(item);
    }
    if !objs.is_empty() {
        let arr = NSArray::from_retained_slice(&objs);
        // NSPasteboardItem은 NSPasteboardWriting을 구현한다.
        let _: bool = unsafe { objc2::msg_send![pb, writeObjects: &*arr] };
    }
}

/// 경로 글자만 복사(⌘⇧C). 클립보드에 남긴다.
pub fn copy(text: &str) {
    copy_to(&NSPasteboard::generalPasteboard(), text);
}

fn copy_to(pb: &NSPasteboard, text: &str) {
    pb.clearContents();
    pb.setString_forType(&NSString::from_str(text), unsafe { NSPasteboardTypeString });
}

/// 파일로 복사(⌘C). Finder에서 복사한 것처럼 파일 주소를 올리고, 글자만 받는 곳을 위해 경로 글자도 함께 둔다.
pub fn copy_files(paths: &[String], text: &str) -> bool {
    write_files(&NSPasteboard::generalPasteboard(), paths, text, false)
}

/// 파일마다 파일 주소 한 항목. 경로 글자는 첫 항목에만 둔다(항목마다 두면 글자를 받는 앱이 경로를 두 번 받는다).
/// `transient`이면 첫 항목에 임시 항목 표시를 붙인다(자동 입력용. 클립보드 관리 앱의 기록에 남지 않게).
fn write_files(pb: &NSPasteboard, paths: &[String], text: &str, transient: bool) -> bool {
    pb.clearContents();
    let mut items = Vec::new();
    for (i, path) in paths.iter().enumerate() {
        let item = NSPasteboardItem::new();
        item.setString_forType(&NSString::from_str(&file_address(path)), unsafe { NSPasteboardTypeFileURL });
        if i == 0 {
            item.setString_forType(&NSString::from_str(text), unsafe { NSPasteboardTypeString });
            if transient {
                item.setData_forType(&NSData::new(), &NSString::from_str(TRANSIENT_TYPE));
            }
        }
        items.push(item);
    }
    let arr = NSArray::from_retained_slice(&items);
    unsafe { objc2::msg_send![pb, writeObjects: &*arr] }
}

/// 절대 경로를 가리키는 파일 주소(`file:///…`). 경로의 바이트를 그대로 적는다.
/// 시스템에 맡기면(`fileURLWithPath`) 한글을 자모로 풀어 적는데, 그러면 주소를 경로로 바꿔 넣는 터미널에
/// 파일 이름이 풀린 글자로 들어간다. 그대로 적으면 목록에 보이는 이름과 같은 글자가 들어간다.
fn file_address(path: &str) -> String {
    let mut out = String::from("file://");
    for b in path.bytes() {
        match b {
            b'A'..=b'Z' | b'a'..=b'z' | b'0'..=b'9' | b'-' | b'.' | b'_' | b'~' | b'/' => out.push(b as char),
            _ => out.push_str(&format!("%{b:02X}")),
        }
    }
    out
}

/// 호출한 앱(pid)에 고른 파일을 붙여넣고, 끝난 뒤 원래 클립보드를 되돌린다.
/// 올리는 것은 ⌘C와 같다(파일 주소와 경로 글자). 무엇을 받을지는 받는 앱이 고른다: 터미널은 경로, 첨부를 받는 앱은 파일.
/// `after`는 메인 스레드에서 지연 실행하는 함수다(패널이 닫히고 대상 앱이 키 입력을 받을 시간을 준다).
pub fn paste_into(pid: i32, paths: &[String], text: &str, after: impl Fn(u64, Box<dyn FnOnce() + Send>)) {
    paste_through(NSPasteboard::generalPasteboard(), pid, paths, text, after);
}

/// ⌘V를 보낸 뒤 원래 클립보드를 되돌리기까지 기다리는 시간(ms). 대상 앱이 붙여넣기를 처리할 시간이다.
const RESTORE_AFTER_MS: u64 = 450;

fn paste_through(
    pb: Retained<NSPasteboard>,
    pid: i32,
    paths: &[String],
    text: &str,
    after: impl Fn(u64, Box<dyn FnOnce() + Send>),
) {
    // 앞선 넣기의 되돌리기가 아직 남아 있고 클립보드가 그때 올린 그대로면, 지금 클립보드에 있는 것은 사용자의
    // 내용이 아니라 우리가 올린 경로다. 그때 저장해 둔 원래 내용을 이어받는다. 그사이 사용자가 복사했다면
    // 그 내용이 새 원본이다.
    let carried = PENDING.with(|p| p.borrow_mut().take()).filter(|p| pb.changeCount() == p.ours).map(|p| p.saved);
    let saved = carried.unwrap_or_else(|| save(&pb));
    if !write_files(&pb, paths, text, true) {
        // 파일 주소를 올리지 못하면 경로 글자만이라도 넣는다.
        pb.clearContents();
        pb.setString_forType(&NSString::from_str(text), unsafe { NSPasteboardTypeString });
        pb.setData_forType(Some(&NSData::new()), &NSString::from_str(TRANSIENT_TYPE));
    }
    let ours = pb.changeCount();
    let serial = SERIAL.with(|n| {
        n.set(n.get() + 1);
        n.get()
    });

    // Retained는 Send가 아니므로 메인 스레드 전용 보관함에 넣어 두고 꺼내 쓴다.
    PENDING.with(|p| *p.borrow_mut() = Some(Pending { pb, saved, ours, serial }));
    after(
        40,
        Box::new(move || unsafe {
            for down in [true, false] {
                let e = CGEventCreateKeyboardEvent(std::ptr::null(), KEY_V, down);
                if e.is_null() {
                    continue;
                }
                CGEventSetFlags(e, FLAG_COMMAND);
                CGEventPostToPid(pid, e);
                CFRelease(e);
            }
        }),
    );
    after(
        RESTORE_AFTER_MS,
        Box::new(move || {
            // 그 뒤에 또 넣었다면 되돌리기는 나중 것이 맡는다. 이 타이머가 먼저 되돌리면 나중 것의 ⌘V가 엉뚱한 내용을 붙인다.
            let mine = PENDING.with(|p| {
                let mut p = p.borrow_mut();
                if p.as_ref().is_some_and(|x| x.serial == serial) {
                    p.take()
                } else {
                    None
                }
            });
            if let Some(Pending { pb, saved, ours, .. }) = mine {
                // 그사이 다른 프로그램이나 사용자가 클립보드를 바꿨으면 되돌리지 않는다.
                if pb.changeCount() == ours {
                    restore(&pb, &saved);
                }
            }
        }),
    );
}

/// 되돌리기를 기다리는 넣기 하나.
struct Pending {
    pb: Retained<NSPasteboard>,
    /// 넣기 전에 사용자 클립보드에 있던 내용.
    saved: Saved,
    /// 우리가 올린 직후의 변경 번호. 달라졌으면 누군가 클립보드를 바꾼 것이다.
    ours: isize,
    serial: u64,
}

thread_local! {
    static PENDING: std::cell::RefCell<Option<Pending>> = const { std::cell::RefCell::new(None) };
    static SERIAL: std::cell::Cell<u64> = const { std::cell::Cell::new(0) };
}

#[cfg(test)]
mod tests {
    use super::*;
    use objc2_foundation::NSURL;

    /// 사용자 클립보드가 아닌 이름 없는 별도 클립보드에 써서 읽어 본다.
    #[test]
    fn file_copy_carries_addresses_and_one_path_text() {
        let pb = NSPasteboard::pasteboardWithUniqueName();
        let paths = vec!["/tmp/recentify 시험/a b.txt".to_string(), "/tmp/recentify 시험/c.png".to_string()];
        let text = r#""/tmp/recentify 시험/a b.txt" "/tmp/recentify 시험/c.png""#;
        assert!(write_files(&pb, &paths, text, false));

        let items = pb.pasteboardItems().unwrap();
        assert_eq!(items.len(), 2);
        let file_url = unsafe { NSPasteboardTypeFileURL };
        let plain = unsafe { NSPasteboardTypeString };
        let addresses: Vec<String> = items.iter().map(|i| i.stringForType(file_url).unwrap().to_string()).collect();
        assert!(
            addresses[0].starts_with("file:///tmp/recentify%20") && addresses[0].ends_with("/a%20b.txt"),
            "{}",
            addresses[0]
        );
        assert!(addresses[1].ends_with("/c.png"), "{}", addresses[1]);
        // 주소를 경로로 되돌리면 원래 경로와 글자 하나까지 같다(한글을 자모로 풀지 않는다).
        for (address, path) in addresses.iter().zip(&paths) {
            let url = NSURL::URLWithString(&NSString::from_str(address)).unwrap();
            assert!(url.isFileURL());
            assert_eq!(url.path().unwrap().to_string(), *path);
        }
        // 경로 글자는 첫 항목에만 있다.
        assert_eq!(items.iter().next().unwrap().stringForType(plain).unwrap().to_string(), text);
        assert!(items.iter().nth(1).unwrap().stringForType(plain).is_none());
        assert_eq!(pb.stringForType(plain).unwrap().to_string(), text);
        // 임시 항목 표시는 없다(명시적 복사는 클립보드 관리 앱의 기록에 남는다).
        assert!(pb.dataForType(&NSString::from_str(TRANSIENT_TYPE)).is_none());
        let _: () = unsafe { objc2::msg_send![&*pb, releaseGlobally] };
    }

    /// Return으로 넣을 때 올리는 것: ⌘C와 같은 파일 주소와 경로 글자에, 임시 항목 표시가 더 붙는다.
    #[test]
    fn insertion_carries_addresses_path_text_and_transient_mark() {
        let pb = NSPasteboard::pasteboardWithUniqueName();
        let paths = vec!["/tmp/recentify 시험/a b.txt".to_string(), "/tmp/recentify 시험/c.png".to_string()];
        let text = r#""/tmp/recentify 시험/a b.txt" "/tmp/recentify 시험/c.png""#;
        assert!(write_files(&pb, &paths, text, true));

        let items = pb.pasteboardItems().unwrap();
        assert_eq!(items.len(), 2);
        let file_url = unsafe { NSPasteboardTypeFileURL };
        assert!(items.iter().all(|i| i.stringForType(file_url).is_some()));
        assert_eq!(pb.stringForType(unsafe { NSPasteboardTypeString }).unwrap().to_string(), text);
        assert!(pb.dataForType(&NSString::from_str(TRANSIENT_TYPE)).is_some());
        let _: () = unsafe { objc2::msg_send![&*pb, releaseGlobally] };
    }

    #[test]
    fn path_copy_has_no_file_address() {
        let pb = NSPasteboard::pasteboardWithUniqueName();
        assert!(write_files(&pb, &["/tmp/a".to_string()], "\"/tmp/a\"", false));
        copy_to(&pb, "\"/tmp/a\"");
        assert_eq!(pb.stringForType(unsafe { NSPasteboardTypeString }).unwrap().to_string(), "\"/tmp/a\"");
        assert!(pb.stringForType(unsafe { NSPasteboardTypeFileURL }).is_none());
        let _: () = unsafe { objc2::msg_send![&*pb, releaseGlobally] };
    }

    type Job = Box<dyn FnOnce() + Send>;

    /// 넣기를 실제로 기다리지 않고 재현한다. ⌘V를 보내는 작업(40 ms)은 실행하지 않고, 되돌리기만 시각 순서로 실행한다.
    fn restores(jobs: std::cell::RefCell<Vec<(u64, Job)>>) -> Vec<(u64, Job)> {
        let mut jobs = jobs.into_inner();
        jobs.sort_by_key(|(at, _)| *at);
        jobs
    }

    /// `after` 자리에 넣는 수집기. 되돌리기 작업만 모으고(시각에 `offset`을 더해), ⌘V를 보내는 작업은 버린다.
    fn collect(jobs: &std::cell::RefCell<Vec<(u64, Job)>>, offset: u64) -> impl Fn(u64, Job) + '_ {
        move |ms, job| {
            if ms == RESTORE_AFTER_MS {
                jobs.borrow_mut().push((ms + offset, job));
            }
        }
    }

    fn text_of(pb: &NSPasteboard) -> String {
        pb.stringForType(unsafe { NSPasteboardTypeString }).map(|s| s.to_string()).unwrap_or_default()
    }

    #[test]
    fn one_insertion_gives_the_clipboard_back() {
        let pb = NSPasteboard::pasteboardWithUniqueName();
        copy_to(&pb, "ORIGINAL");
        let jobs = std::cell::RefCell::new(Vec::new());
        paste_through(pb.clone(), 0, &["/tmp/one".to_string()], "/tmp/one", collect(&jobs, 0));
        assert_eq!(text_of(&pb), "/tmp/one");
        for (_, job) in restores(jobs) {
            job();
        }
        assert_eq!(text_of(&pb), "ORIGINAL");
        let _: () = unsafe { objc2::msg_send![&*pb, releaseGlobally] };
    }

    /// 되돌리기 전에 한 번 더 넣어도 처음의 클립보드 내용이 돌아온다. 앞선 타이머는 나중 넣기를 건드리지 않는다.
    #[test]
    fn two_quick_insertions_give_the_original_clipboard_back() {
        let pb = NSPasteboard::pasteboardWithUniqueName();
        copy_to(&pb, "ORIGINAL");
        let jobs = std::cell::RefCell::new(Vec::new());
        paste_through(pb.clone(), 0, &["/tmp/one".to_string()], "/tmp/one", collect(&jobs, 0));
        // 300 ms 뒤에 두 번째 넣기.
        paste_through(pb.clone(), 0, &["/tmp/two".to_string()], "/tmp/two", collect(&jobs, 300));
        let mut seen = Vec::new();
        for (at, job) in restores(jobs) {
            job();
            seen.push((at, text_of(&pb)));
        }
        // 첫 타이머(450 ms)는 두 번째가 붙여넣을 내용을 그대로 두고, 두 번째 타이머(750 ms)가 원래 내용을 되돌린다.
        assert_eq!(seen, [(450, "/tmp/two".to_string()), (750, "ORIGINAL".to_string())]);
        let _: () = unsafe { objc2::msg_send![&*pb, releaseGlobally] };
    }

    /// 넣은 뒤 되돌리기 전에 사용자가 직접 복사했으면 그 내용을 지킨다. 그 뒤에 또 넣으면 그 내용이 새 원본이다.
    #[test]
    fn a_copy_made_between_insertions_becomes_the_clipboard_to_give_back() {
        let pb = NSPasteboard::pasteboardWithUniqueName();
        copy_to(&pb, "ORIGINAL");
        let jobs = std::cell::RefCell::new(Vec::new());
        paste_through(pb.clone(), 0, &["/tmp/one".to_string()], "/tmp/one", collect(&jobs, 0));
        copy_to(&pb, "USER COPY");
        paste_through(pb.clone(), 0, &["/tmp/two".to_string()], "/tmp/two", collect(&jobs, 300));
        for (_, job) in restores(jobs) {
            job();
        }
        assert_eq!(text_of(&pb), "USER COPY");
        let _: () = unsafe { objc2::msg_send![&*pb, releaseGlobally] };
    }
}
