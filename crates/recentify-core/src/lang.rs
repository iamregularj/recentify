//! 화면에 보이는 문구의 언어.
//!
//! 문구는 쓰는 자리에 언어별로 나란히 적는다: `tr("넣기", "Insert", "挿入")`.
//! 언어를 더하면 `tr`의 인자가 늘어 컴파일러가 빠진 자리를 모두 짚는다. 언어가 더 늘어 줄이 길어지면 표로 옮긴다.

use std::sync::atomic::{AtomicU8, Ordering};

/// 실제로 보여 줄 언어.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Lang {
    Ko,
    En,
    Ja,
}

/// 사용자가 고른 설정. `System`이면 시스템의 선호 언어를 따른다.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum Language {
    #[default]
    System,
    En,
    Ko,
    Ja,
}

impl Language {
    /// 설정 파일과 `RECENTIFY_LANG`에 적는 이름.
    pub fn name(self) -> Option<&'static str> {
        match self {
            Language::System => None,
            Language::En => Some("en"),
            Language::Ko => Some("ko"),
            Language::Ja => Some("ja"),
        }
    }

    pub fn from_name(name: &str) -> Option<Language> {
        match name {
            "system" => Some(Language::System),
            "en" => Some(Language::En),
            "ko" => Some(Language::Ko),
            "ja" => Some(Language::Ja),
            _ => None,
        }
    }
}

/// 보여 줄 언어를 정한다. 설정이 `System`이면 시스템의 선호 언어 첫째가 한국어면 한국어, 일본어면 일본어, 그 밖에는 영어다.
/// `preferred`는 `ko-KR`, `en-US`, `ko_KR.UTF-8` 같은 표기를 순서대로 담는다.
pub fn resolve(setting: Language, preferred: &[String]) -> Lang {
    match setting {
        Language::En => Lang::En,
        Language::Ko => Lang::Ko,
        Language::Ja => Lang::Ja,
        Language::System => match preferred.first() {
            Some(first) if is_language(first, "ko") => Lang::Ko,
            Some(first) if is_language(first, "ja") => Lang::Ja,
            _ => Lang::En,
        },
    }
}

/// `tag`의 언어 부분이 `code`인지 본다. `kok-IN`처럼 앞 글자만 같은 다른 언어는 아니다.
fn is_language(tag: &str, code: &str) -> bool {
    let t = tag.to_ascii_lowercase();
    match t.strip_prefix(code) {
        Some(rest) => rest.is_empty() || rest.starts_with('-') || rest.starts_with('_'),
        None => false,
    }
}

// 정하기 전에는 한국어다. 문구를 검사하는 단위 테스트가 실행 환경의 언어에 흔들리지 않게 하려는 것이다.
static CURRENT: AtomicU8 = AtomicU8::new(0);

pub fn set(lang: Lang) {
    CURRENT.store(lang as u8, Ordering::Relaxed);
}

pub fn current() -> Lang {
    match CURRENT.load(Ordering::Relaxed) {
        v if v == Lang::En as u8 => Lang::En,
        v if v == Lang::Ja as u8 => Lang::Ja,
        _ => Lang::Ko,
    }
}

/// 지금 언어의 문구를 고른다.
pub fn tr<'a>(ko: &'a str, en: &'a str, ja: &'a str) -> &'a str {
    pick(current(), ko, en, ja)
}

/// 주어진 언어의 문구를 고른다. 언어를 인자로 받는 함수와 테스트에서 쓴다.
pub fn pick<'a>(lang: Lang, ko: &'a str, en: &'a str, ja: &'a str) -> &'a str {
    match lang {
        Lang::Ko => ko,
        Lang::En => en,
        Lang::Ja => ja,
    }
}
