//! 보여 줄 언어를 정한다.

use recentify_core::lang::{self, Language};

/// 설정의 언어를 적용한다. `System`이면 시스템의 선호 언어를 따른다.
pub fn apply(setting: Language) {
    // RECENTIFY_LANG(en, ko, ja)은 테스트에서 실행 환경과 상관없이 언어를 고정할 때만 쓴다.
    // `system`이나 모르는 값이면 고정하지 않는다.
    let forced =
        std::env::var("RECENTIFY_LANG").ok().and_then(|v| Language::from_name(&v)).filter(|l| *l != Language::System);
    lang::set(lang::resolve(forced.unwrap_or(setting), &preferred()));
}

#[cfg(target_os = "macos")]
fn preferred() -> Vec<String> {
    objc2_foundation::NSLocale::preferredLanguages().iter().map(|s| s.to_string()).collect()
}

#[cfg(not(target_os = "macos"))]
fn preferred() -> Vec<String> {
    ["LC_ALL", "LC_MESSAGES", "LANG"].iter().filter_map(|k| std::env::var(k).ok()).filter(|v| !v.is_empty()).collect()
}
