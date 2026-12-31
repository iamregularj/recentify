//! 고른 파일을 기본 앱으로 열거나(⌘Return) 파일이 든 폴더를 연다(⌘R). 열면 실행되는 파일은 열지 않는다.

use objc2::msg_send;
use objc2::rc::Retained;
use objc2::runtime::{AnyClass, AnyObject};
use objc2_app_kit::NSWorkspace;
use objc2_foundation::{NSArray, NSString, NSURLContentTypeKey, NSURL};

/// 열면 실행되는 종류. 시스템이 정한 파일 종류가 이 중 하나에 속하면 열지 않는다.
/// 뒤의 셋은 실행 파일은 아니지만 열면 명령을 돌리거나 다른 대상을 연다: 터미널 설정 파일(`.terminal`)은
/// 시작 명령을 담을 수 있고, 위치 파일(`.fileloc`, `.inetloc`)은 가리키는 파일이나 주소를 연다.
const RUNS: [&str; 7] = [
    "public.executable",
    "com.apple.application",
    "com.apple.terminal.shell-script",
    "com.sun.java-archive",
    "com.apple.terminal.settings",
    "com.apple.file-internet-location",
    "com.apple.generic-internet-location",
];

/// 열지 않는 이유.
#[derive(Debug, PartialEq)]
pub enum Refusal {
    /// 열면 실행된다.
    Runs,
    /// 이 종류를 열 앱이 없다.
    NoApp,
}

fn url(path: &str) -> Retained<NSURL> {
    NSURL::fileURLWithPath(&NSString::from_str(path))
}

/// 시스템이 정한 파일 종류(UTType)가 `identifier`에 속하는지. 종류를 알 수 없으면 None.
fn conforms(path: &str, identifier: &str) -> Option<bool> {
    let mut value: Option<Retained<AnyObject>> = None;
    unsafe { url(path).getResourceValue_forKey_error(&mut value, NSURLContentTypeKey) }.ok()?;
    let kind = value?;
    let class = AnyClass::get(c"UTType")?;
    let other: Option<Retained<AnyObject>> =
        unsafe { msg_send![class, typeWithIdentifier: &*NSString::from_str(identifier)] };
    let other = other?;
    Some(unsafe { msg_send![&*kind, conformsToType: &*other] })
}

/// 열면 실행되는 파일인지. 종류를 알 수 없으면, 확장자 없이 실행 권한이 있는 파일을 실행 파일로 본다.
pub fn runs_when_opened(path: &str) -> bool {
    let mut known = false;
    for id in RUNS {
        match conforms(path, id) {
            Some(true) => return true,
            Some(false) => known = true,
            None => {}
        }
    }
    if known {
        return false;
    }
    use std::os::unix::fs::PermissionsExt;
    let p = std::path::Path::new(path);
    let executable = std::fs::metadata(p).map(|m| m.permissions().mode() & 0o111 != 0).unwrap_or(false);
    executable && p.extension().is_none()
}

/// 열기 전에 확인한다. 열어도 되면 None.
pub fn refusal(path: &str) -> Option<Refusal> {
    if runs_when_opened(path) {
        return Some(Refusal::Runs);
    }
    if NSWorkspace::sharedWorkspace().URLForApplicationToOpenURL(&url(path)).is_none() {
        return Some(Refusal::NoApp);
    }
    None
}

/// 기본 앱으로 연다. 시스템이 받아들였으면 true.
pub fn open(path: &str) -> bool {
    NSWorkspace::sharedWorkspace().openURL(&url(path))
}

/// 파일이 든 폴더를 Finder에서 열고 그 파일들을 선택한다(`open -R`과 같다). 파일을 열거나 실행하지 않는다.
pub fn reveal(paths: &[String]) {
    let urls: Vec<Retained<NSURL>> = paths.iter().map(|p| url(p)).collect();
    NSWorkspace::sharedWorkspace().activateFileViewerSelectingURLs(&NSArray::from_retained_slice(&urls));
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::os::unix::fs::PermissionsExt;

    #[test]
    fn files_that_run_are_refused() {
        let dir = std::env::temp_dir().join(format!("recentify-open-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let make = |name: &str, mode: u32| {
            let p = dir.join(name);
            std::fs::write(&p, "echo hi\n").unwrap();
            std::fs::set_permissions(&p, std::fs::Permissions::from_mode(mode)).unwrap();
            p.to_string_lossy().into_owned()
        };
        // 터미널이 실행하는 스크립트, 확장자 없는 실행 파일, jar는 열지 않는다.
        assert!(runs_when_opened(&make("run.command", 0o755)));
        assert!(runs_when_opened(&make("tool", 0o755)));
        assert!(runs_when_opened(&make("app.jar", 0o644)));
        assert_eq!(refusal(&make("again.command", 0o644)), Some(Refusal::Runs));
        // 열면 명령을 돌리거나 다른 대상을 여는 파일도 열지 않는다.
        assert!(runs_when_opened(&make("profile.terminal", 0o644)));
        assert!(runs_when_opened(&make("elsewhere.fileloc", 0o644)));
        assert!(runs_when_opened(&make("server.inetloc", 0o644)));
        // 문서는 실행 권한이 붙어 있어도 문서다(다른 파일 시스템에서 옮긴 파일에 흔하다).
        assert!(!runs_when_opened(&make("notes.txt", 0o644)));
        assert!(!runs_when_opened(&make("photo.png", 0o755)));
        assert!(!runs_when_opened(&make("notes.md", 0o755)));
        std::fs::remove_dir_all(&dir).unwrap();
    }
}
