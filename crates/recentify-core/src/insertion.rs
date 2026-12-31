//! 경로 입력 형식. 지금은 POSIX 경로 규칙만 있다.
//! Windows 경로는 역슬래시가 구분자이므로 같은 이스케이프를 쓰면 안 된다. 지원을 시작할 때 따로 정한다.

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum InsertionError {
    /// 넣을 경로가 없다.
    Empty,
    /// 절대 경로가 아니다.
    NotAbsolute(String),
    /// 개행, 탭, ESC 같은 제어 문자나 줄 구분 문자가 들어 있다.
    UnsafeCharacter(String),
}

/// 큰따옴표로 감싸고 내부의 역슬래시와 큰따옴표를 이스케이프한다.
pub fn quote_posix(path: &str) -> String {
    let mut out = String::with_capacity(path.len() + 2);
    out.push('"');
    for c in path.chars() {
        if c == '\\' || c == '"' {
            out.push('\\');
        }
        out.push(c);
    }
    out.push('"');
    out
}

/// 일반 범주 Cc(C0·C1 제어 문자)와 줄·문단 구분 문자(U+2028, U+2029)를 막는다.
pub fn contains_unsafe_character(text: &str) -> bool {
    text.chars().any(|c| c.is_control() || c == '\u{2028}' || c == '\u{2029}')
}

/// 선택한 순서대로 경로를 이어 붙인다. 하나라도 문제가 있으면 전체를 거부한다.
pub fn insertion_text<S: AsRef<str>>(paths: &[S]) -> Result<String, InsertionError> {
    if paths.is_empty() {
        return Err(InsertionError::Empty);
    }
    for p in paths {
        let p = p.as_ref();
        if !p.starts_with('/') {
            return Err(InsertionError::NotAbsolute(p.to_string()));
        }
        if contains_unsafe_character(p) {
            return Err(InsertionError::UnsafeCharacter(p.to_string()));
        }
    }
    Ok(paths.iter().map(|p| quote_posix(p.as_ref())).collect::<Vec<_>>().join(" "))
}
