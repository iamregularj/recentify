//! 로그인할 때 시작. macOS의 로그인 항목에 이 앱을 올리거나 내린다(SMAppService, macOS 13 이상).
//! 상태는 설정 파일에 적지 않고 시스템에 묻는다: 사용자가 시스템 설정에서 꺼도 그대로 보인다.

use objc2::msg_send;
use objc2::rc::Retained;
use objc2::runtime::{AnyClass, AnyObject};
use objc2_foundation::NSError;

#[link(name = "ServiceManagement", kind = "framework")]
extern "C" {}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Status {
    Off,
    On,
    /// 등록했지만 사용자가 시스템 설정의 로그인 항목에서 꺼 두었다.
    NeedsApproval,
    /// 앱 묶음(Recentify.app)으로 실행하지 않아 등록할 수 없다.
    Unavailable,
}

/// 앱 묶음 안에서 실행 중인지(묶음 식별자가 있는지). 실행 파일만 따로 돌리면 로그인 항목으로 올릴 수 없다.
fn bundled() -> bool {
    let Some(class) = AnyClass::get(c"NSBundle") else { return false };
    unsafe {
        let bundle: Option<Retained<AnyObject>> = msg_send![class, mainBundle];
        let Some(bundle) = bundle else { return false };
        let id: Option<Retained<AnyObject>> = msg_send![&*bundle, bundleIdentifier];
        id.is_some()
    }
}

fn service() -> Option<Retained<AnyObject>> {
    if !bundled() {
        return None;
    }
    let class = AnyClass::get(c"SMAppService")?;
    unsafe { msg_send![class, mainAppService] }
}

pub fn status() -> Status {
    let Some(service) = service() else { return Status::Unavailable };
    let raw: isize = unsafe { msg_send![&*service, status] };
    // 0 등록 안 함, 1 켜짐, 2 사용자 승인 필요, 3 찾지 못함. 한 번도 올린 적이 없는 앱은 3으로 나오기도 해서 꺼짐으로 본다.
    match raw {
        1 => Status::On,
        2 => Status::NeedsApproval,
        _ => Status::Off,
    }
}

/// 로그인 항목에 올리거나 내린다. 실패하면 시스템이 준 설명을 돌려준다.
pub fn set(on: bool) -> Result<(), String> {
    let Some(service) = service() else { return Err("SMAppService".into()) };
    let done: Result<(), Retained<NSError>> = unsafe {
        if on {
            msg_send![&*service, registerAndReturnError: _]
        } else {
            msg_send![&*service, unregisterAndReturnError: _]
        }
    };
    done.map_err(|e| e.localizedDescription().to_string())
}

/// 시스템 설정의 로그인 항목 화면을 연다(사용자가 거기서 꺼 둔 것을 다시 켤 때).
pub fn open_settings() {
    if let Some(class) = AnyClass::get(c"SMAppService") {
        let _: () = unsafe { msg_send![class, openSystemSettingsLoginItems] };
    }
}
