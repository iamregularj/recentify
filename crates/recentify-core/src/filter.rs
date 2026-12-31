//! 제외 규칙. 일반 파일만 남기고, 하위 폴더를 포함할 때 들어가지 않을 폴더를 정한다.

/// 다운로드 중인 임시 파일의 확장자.
pub const TEMPORARY_SUFFIXES: [&str; 3] = [".download", ".crdownload", ".part"];

pub fn is_candidate(name: &str, is_regular_file: bool, is_symlink: bool, is_hidden: bool) -> bool {
    if !is_regular_file || is_symlink || is_hidden || name.starts_with('.') {
        return false;
    }
    let bytes = name.as_bytes();
    !TEMPORARY_SUFFIXES
        .iter()
        .any(|s| bytes.len() >= s.len() && bytes[bytes.len() - s.len()..].eq_ignore_ascii_case(s.as_bytes()))
}

/// 하위 폴더를 포함할 때 이름만으로 건너뛰는 폴더. 의존성이나 생성물이 수천 개씩 들어 있어
/// 최근 파일 목록을 덮어 버리는 것들이다. 숨김 폴더(`.git`, `.venv` 등)는 따로 건너뛴다.
pub const EXCLUDED_DIRS: [&str; 5] = ["node_modules", "__pycache__", "venv", "Pods", "DerivedData"];

/// Finder가 파일 하나처럼 보여 주는 폴더(패키지)의 확장자. 안으로 들어가지 않는다.
pub const PACKAGE_SUFFIXES: [&str; 12] = [
    ".app",
    ".framework",
    ".bundle",
    ".plugin",
    ".kext",
    ".xcodeproj",
    ".xcworkspace",
    ".xcassets",
    ".playground",
    ".photoslibrary",
    ".rtfd",
    ".lproj",
];

/// 이 파일이 들어 있는 하위 폴더는 캐시 폴더로 보고 통째로 건너뛴다(Cache Directory Tagging 규약).
/// Cargo의 `target` 등이 이 표시를 남긴다.
pub const CACHE_TAG: &str = "CACHEDIR.TAG";

/// 하위 폴더를 포함할 때 이 폴더 안으로 들어갈지. 심볼릭 링크는 호출하는 쪽에서 이미 걸러 낸다.
pub fn should_descend(name: &str, is_hidden: bool) -> bool {
    if is_hidden || name.starts_with('.') || EXCLUDED_DIRS.contains(&name) {
        return false;
    }
    let bytes = name.as_bytes();
    !PACKAGE_SUFFIXES
        .iter()
        .any(|s| bytes.len() > s.len() && bytes[bytes.len() - s.len()..].eq_ignore_ascii_case(s.as_bytes()))
}

/// 사용자가 제외한 하위 폴더. 등록한 폴더 기준 상대 경로를 절대 경로로 바꿔 들고 있다.
/// 이름이 같은 다른 폴더에는 적용하지 않는다: 경로가 정확히 같은 폴더와 그 아래만 제외한다.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Excluded(Vec<String>);

impl Excluded {
    /// `root`는 등록한 폴더 경로(`/`로 끝남), `relative`는 [`normalize_exclude`]를 거친 상대 경로.
    pub fn new(root: &str, relative: &[String]) -> Excluded {
        Excluded(relative.iter().map(|r| format!("{root}{r}/")).collect())
    }

    pub fn is_empty(&self) -> bool {
        self.0.is_empty()
    }

    /// 이 폴더(`/`로 끝남)가 제외한 폴더 그 자체인지. 위에서부터 내려가며 읽을 때 쓴다.
    pub fn is_dir(&self, dir: &str) -> bool {
        self.0.iter().any(|x| x == dir)
    }

    /// 이 경로(파일이든 폴더든, `/`로 끝나지 않음)가 제외한 폴더이거나 그 아래인지.
    pub fn covers(&self, path: &str) -> bool {
        self.0.iter().any(|x| path.starts_with(x.as_str()) || (x.len() == path.len() + 1 && x.starts_with(path)))
    }
}

/// 제외할 하위 폴더의 상대 경로를 정리한다: 앞뒤 `/`와 `./`, 겹친 `/`를 없앤다.
/// 비었거나 `..`으로 밖을 가리키면 None.
pub fn normalize_exclude(relative: &str) -> Option<String> {
    let parts: Vec<&str> = relative.split('/').filter(|p| !p.is_empty() && *p != ".").collect();
    if parts.is_empty() || parts.contains(&"..") {
        return None;
    }
    Some(parts.join("/"))
}
