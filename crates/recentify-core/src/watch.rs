//! macOS 파일 변경 알림(FSEvents). 폴더 하나와 그 아래 전체에서 바뀐 파일의 경로를 받는다.
//! 파일 내용은 읽지 않는다. 알림은 전용 대기열(백그라운드 스레드)에서 온다.

use std::ffi::{c_char, c_void, CStr, CString};
use std::path::Path;

/// 알림 하나: 경로와 FSEvents 플래그.
pub type Event<'a> = (&'a str, u32);
type Callback = Box<dyn Fn(&[Event]) + Send + Sync>;

/// 알림이 밀려 일부를 잃었다. 이 경로 아래를 다시 읽어야 한다.
pub const MUST_RESCAN: u32 = 0x1 | 0x2 | 0x4;
pub const ROOT_CHANGED: u32 = 0x20;
pub const ITEM_RENAMED: u32 = 0x800;
pub const ITEM_IS_DIR: u32 = 0x2_0000;

const SINCE_NOW: u64 = u64::MAX;
const CREATE_NO_DEFER: u32 = 0x2;
const CREATE_WATCH_ROOT: u32 = 0x4;
const CREATE_FILE_EVENTS: u32 = 0x10;
const UTF8: u32 = 0x0800_0100;
const QOS_CLASS_UTILITY: u32 = 0x11;

#[repr(C)]
struct Opaque {
    _private: [u8; 0],
}

#[repr(C)]
struct Context {
    version: isize,
    info: *mut c_void,
    retain: *const c_void,
    release: *const c_void,
    copy_description: *const c_void,
}

type StreamCallback = extern "C" fn(*const c_void, *mut c_void, usize, *mut c_void, *const u32, *const u64);

#[link(name = "CoreFoundation", kind = "framework")]
extern "C" {
    static kCFTypeArrayCallBacks: Opaque;
    fn CFStringCreateWithBytes(
        alloc: *const c_void,
        bytes: *const u8,
        len: isize,
        encoding: u32,
        external: u8,
    ) -> *const c_void;
    fn CFArrayCreate(
        alloc: *const c_void,
        values: *const *const c_void,
        count: isize,
        callbacks: *const Opaque,
    ) -> *const c_void;
    fn CFRelease(obj: *const c_void);
}

#[link(name = "CoreServices", kind = "framework")]
extern "C" {
    fn FSEventStreamCreate(
        alloc: *const c_void,
        callback: StreamCallback,
        context: *const Context,
        paths: *const c_void,
        since: u64,
        latency: f64,
        flags: u32,
    ) -> *mut c_void;
    fn FSEventStreamSetDispatchQueue(stream: *mut c_void, queue: *mut c_void);
    fn FSEventStreamStart(stream: *mut c_void) -> u8;
    fn FSEventStreamFlushSync(stream: *mut c_void);
    fn FSEventStreamStop(stream: *mut c_void);
    fn FSEventStreamInvalidate(stream: *mut c_void);
    fn FSEventStreamRelease(stream: *mut c_void);
}

extern "C" {
    fn dispatch_queue_create(label: *const c_char, attr: *const c_void) -> *mut c_void;
    fn dispatch_queue_attr_make_with_qos_class(attr: *const c_void, qos: u32, relative: i32) -> *const c_void;
    fn dispatch_sync_f(queue: *mut c_void, context: *mut c_void, work: extern "C" fn(*mut c_void));
    fn dispatch_release(object: *mut c_void);
}

extern "C" fn deliver(
    _s: *const c_void,
    info: *mut c_void,
    n: usize,
    paths: *mut c_void,
    flags: *const u32,
    _ids: *const u64,
) {
    // 패닉이 C 호출 스택을 넘어가지 않게 한다.
    let _ = std::panic::catch_unwind(|| unsafe {
        let callback = &*(info as *const Callback);
        let paths = std::slice::from_raw_parts(paths as *const *const c_char, n);
        let flags = std::slice::from_raw_parts(flags, n);
        let events: Vec<Event> =
            paths.iter().zip(flags).filter_map(|(p, f)| Some((CStr::from_ptr(*p).to_str().ok()?, *f))).collect();
        callback(&events);
    });
}

extern "C" fn nothing(_: *mut c_void) {}

pub struct Watcher {
    stream: *mut c_void,
    queue: *mut c_void,
    info: *mut Callback,
}

// 스트림과 대기열은 스레드에 묶이지 않는다. 콜백은 Send + Sync다.
unsafe impl Send for Watcher {}
unsafe impl Sync for Watcher {}

impl Watcher {
    /// `folder` 아래의 변경을 `latency`초 단위로 묶어 `callback`에 전한다. 조용하던 폴더의 첫 변경은 바로 전한다.
    pub fn start(folder: &Path, latency: f64, callback: impl Fn(&[Event]) + Send + Sync + 'static) -> Option<Watcher> {
        let path = folder.to_str()?;
        unsafe {
            let cf_path = CFStringCreateWithBytes(std::ptr::null(), path.as_ptr(), path.len() as isize, UTF8, 0);
            if cf_path.is_null() {
                return None;
            }
            let paths = CFArrayCreate(std::ptr::null(), &cf_path, 1, &kCFTypeArrayCallBacks);
            CFRelease(cf_path);
            if paths.is_null() {
                return None;
            }
            let info: *mut Callback = Box::into_raw(Box::new(Box::new(callback)));
            let context = Context {
                version: 0,
                info: info as *mut c_void,
                retain: std::ptr::null(),
                release: std::ptr::null(),
                copy_description: std::ptr::null(),
            };
            let stream = FSEventStreamCreate(
                std::ptr::null(),
                deliver,
                &context,
                paths,
                SINCE_NOW,
                latency,
                CREATE_NO_DEFER | CREATE_WATCH_ROOT | CREATE_FILE_EVENTS,
            );
            CFRelease(paths);
            if stream.is_null() {
                drop(Box::from_raw(info));
                return None;
            }
            let label = CString::new("recentify.watch").ok()?;
            let attr = dispatch_queue_attr_make_with_qos_class(std::ptr::null(), QOS_CLASS_UTILITY, 0);
            let queue = dispatch_queue_create(label.as_ptr(), attr);
            FSEventStreamSetDispatchQueue(stream, queue);
            let watcher = Watcher { stream, queue, info };
            (FSEventStreamStart(stream) != 0).then_some(watcher)
        }
    }

    /// 아직 전하지 않은 알림을 지금 전하고, 콜백이 끝날 때까지 기다린다. 콜백 안에서 부르면 안 된다.
    pub fn flush(&self) {
        unsafe { FSEventStreamFlushSync(self.stream) }
    }
}

impl Drop for Watcher {
    fn drop(&mut self) {
        unsafe {
            FSEventStreamStop(self.stream);
            FSEventStreamInvalidate(self.stream);
            // 대기열에 남은 콜백이 끝난 뒤에 콜백을 지운다.
            dispatch_sync_f(self.queue, std::ptr::null_mut(), nothing);
            FSEventStreamRelease(self.stream);
            dispatch_release(self.queue);
            drop(Box::from_raw(self.info));
        }
    }
}
