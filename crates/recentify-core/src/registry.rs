//! 폴더 등록 규칙. 별칭 경로나 중복 등록으로 같은 폴더가 두 번 나오지 않게 한다.

use std::collections::HashSet;
use std::path::{Component, Path, PathBuf};

/// 경로를 글자 그대로 표준화한다. 상대 경로는 현재 폴더 기준 절대 경로로 바꾸고 `.`과 `..`, 끝의 `/`를 정리한다.
/// 심볼릭 링크는 풀지 않는다. 사용자가 등록한 표기를 목록과 삽입 경로에 그대로 쓰기 위해서다.
pub fn normalize(path: &Path) -> PathBuf {
    let abs = if path.is_absolute() {
        path.to_path_buf()
    } else {
        std::env::current_dir().map(|d| d.join(path)).unwrap_or_else(|_| path.to_path_buf())
    };
    let mut out = PathBuf::new();
    for c in abs.components() {
        match c {
            Component::CurDir => {}
            Component::ParentDir => {
                out.pop();
            }
            other => out.push(other.as_os_str()),
        }
    }
    out
}

/// 같은 디렉터리를 가리키는 항목은 처음 것만 남긴다. 장치와 inode로 비교하고,
/// 지금 접근할 수 없는 폴더는 표준화한 경로로 비교한다.
pub fn deduplicated(folders: &[PathBuf]) -> Vec<PathBuf> {
    let firsts = first_of_each(folders.iter().map(PathBuf::as_path));
    folders.iter().zip(firsts).filter(|(_, first)| *first).map(|(f, _)| normalize(f)).collect()
}

/// 폴더마다, 앞에 같은 디렉터리를 가리키는 항목이 없었는지. 폴더 하나에 파일 시스템을 한 번만 묻는다
/// (쌍마다 [`same_folder`]로 비교하면 폴더 수의 제곱만큼 묻는다).
pub fn first_of_each<'a>(folders: impl IntoIterator<Item = &'a Path>) -> Vec<bool> {
    let mut seen_ids = HashSet::new();
    let mut seen_paths = HashSet::new();
    folders
        .into_iter()
        .map(|f| {
            let norm = normalize(f);
            let canonical = std::fs::canonicalize(&norm).unwrap_or(norm);
            match identity(&canonical) {
                Some(id) => seen_ids.insert(id) && seen_paths.insert(canonical),
                None => seen_paths.insert(canonical),
            }
        })
        .collect()
}

/// 두 경로가 같은 디렉터리를 가리키는지. 지금 접근할 수 없으면 표준화한 경로로 비교한다.
pub fn same_folder(a: &Path, b: &Path) -> bool {
    let (na, nb) = (normalize(a), normalize(b));
    if na == nb {
        return true;
    }
    let (ca, cb) = (std::fs::canonicalize(&na), std::fs::canonicalize(&nb));
    match (ca, cb) {
        (Ok(ca), Ok(cb)) => ca == cb || matches!((identity(&ca), identity(&cb)), (Some(x), Some(y)) if x == y),
        _ => false,
    }
}

#[cfg(unix)]
fn identity(p: &Path) -> Option<(u64, u64)> {
    use std::os::unix::fs::MetadataExt;
    std::fs::metadata(p).ok().map(|m| (m.dev(), m.ino()))
}

#[cfg(not(unix))]
fn identity(_p: &Path) -> Option<(u64, u64)> {
    None
}

/// `sub`가 `root` 아래의 폴더면 `root` 기준 상대 경로를 돌려준다(제외할 하위 폴더를 설정에 적을 때 쓴다).
/// `sub`가 상대 경로면 `root` 기준으로 본다. 디스크에 있는 폴더는 파일 시스템이 저장한 표기(대소문자,
/// 한글의 결합 방식)로 맞춘다. 목록을 읽을 때 나오는 이름과 글자 단위로 같아야 제외가 듣기 때문이다.
/// `root` 자신이거나 밖이면 None.
pub fn relative_under(root: &Path, sub: &Path) -> Option<String> {
    let sub = if sub.is_absolute() { sub.to_path_buf() } else { root.join(sub) };
    let on_disk = match (std::fs::canonicalize(root), std::fs::canonicalize(&sub)) {
        (Ok(r), Ok(s)) => s.strip_prefix(&r).ok().map(Path::to_path_buf),
        _ => None,
    };
    let rel = match on_disk {
        Some(rel) => rel,
        None => normalize(&sub).strip_prefix(normalize(root)).ok()?.to_path_buf(),
    };
    crate::filter::normalize_exclude(rel.to_str()?)
}
