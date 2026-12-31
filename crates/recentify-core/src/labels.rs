//! 출처 폴더 표시 이름. 이름이 같은 폴더는 구분될 때까지 상위 경로를 덧붙인다.

use std::collections::HashMap;

pub fn folder_labels<S: AsRef<str>>(folder_paths: &[S]) -> Vec<String> {
    let parts: Vec<Vec<&str>> =
        folder_paths.iter().map(|p| p.as_ref().split('/').filter(|s| !s.is_empty()).collect()).collect();
    let mut depth = vec![1usize; parts.len()];
    let label = |i: usize, depth: &[usize]| -> String {
        let p = &parts[i];
        if p.is_empty() {
            return "/".to_string();
        }
        p[p.len().saturating_sub(depth[i])..].join("/")
    };
    loop {
        let mut groups: HashMap<String, Vec<usize>> = HashMap::new();
        for i in 0..parts.len() {
            groups.entry(label(i, &depth)).or_default().push(i);
        }
        let mut changed = false;
        for members in groups.values().filter(|m| m.len() > 1) {
            for &i in members {
                if depth[i] < parts[i].len() {
                    depth[i] += 1;
                    changed = true;
                }
            }
        }
        if !changed {
            break;
        }
    }
    (0..parts.len()).map(|i| label(i, &depth)).collect()
}

/// 하위 폴더에서 나온 파일의 위치 표시. 등록 폴더의 표시 이름 뒤에 하위 경로를 붙인다.
/// 등록 폴더 바로 아래의 파일이면 표시 이름만 돌려준다.
/// 홈 폴더 아래의 경로를 `~`로 줄여 적는다. 홈 폴더 자신이거나 그 아래일 때만 줄인다
/// (`/Users/ann`이 홈일 때 `/Users/annkim/a`는 그대로 둔다).
pub fn home_relative(path: &str, home: &str) -> String {
    let home = home.trim_end_matches('/');
    match path.strip_prefix(home) {
        Some(rest) if !home.is_empty() && (rest.is_empty() || rest.starts_with('/')) => format!("~{rest}"),
        _ => path.to_string(),
    }
}

pub fn location(label: &str, folder_path: &str, file_path: &str) -> String {
    let base = folder_path.trim_end_matches('/');
    let inner = file_path
        .strip_prefix(base)
        .and_then(|rest| rest.strip_prefix('/'))
        .and_then(|rest| rest.rsplit_once('/'))
        .map(|(dir, _name)| dir);
    match inner {
        Some(dir) if !dir.is_empty() => format!("{label}/{dir}"),
        _ => label.to_string(),
    }
}
