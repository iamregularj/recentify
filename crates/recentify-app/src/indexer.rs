//! 큰 폴더의 최근 파일 색인을 살려 두는 곳. 한도를 넘는 폴더에만 만들고,
//! 설정에서 빠진 폴더의 색인은 버린다. 그런 폴더가 없으면 이 모듈은 아무 일도 하지 않는다.

use recentify_core::index::DEFAULT_CAPACITY;
use recentify_core::live::Live;
use recentify_core::scan::{exceeds_limits, Folder, TreeLimits};
use recentify_core::Entry;
use std::path::PathBuf;
use std::sync::{Mutex, MutexGuard};

/// 색인 하나: 폴더, 그 색인을 만들 때의 제외 목록, 색인. 제외 목록이 바뀌면 다른 색인으로 본다.
type Kept = (PathBuf, Vec<String>, Live);

static LIVE: Mutex<Vec<Kept>> = Mutex::new(Vec::new());

fn same(kept: &Kept, f: &Folder) -> bool {
    kept.0 == f.path && kept.1 == f.exclude
}

fn live() -> MutexGuard<'static, Vec<Kept>> {
    LIVE.lock().unwrap_or_else(|poisoned| poisoned.into_inner())
}

/// 설정에 없거나 ‘하위 폴더 포함’이 꺼졌거나 제외 목록이 바뀐 폴더의 색인을 버린다.
pub fn keep_only(folders: &[Folder]) {
    live().retain(|kept| folders.iter().any(|f| f.recursive && same(kept, f)));
}

/// 이 폴더의 색인이 준비됐으면 방금 일어난 변경까지 반영한 최근 파일을 내준다.
pub fn snapshot(folder_index: usize, folder: &Folder) -> Option<Vec<Entry>> {
    let all = live();
    let (_, _, index) = all.iter().find(|kept| same(kept, folder))?;
    index.snapshot(folder_index).map(|s| s.entries)
}

/// 이 폴더의 색인을 채우기 시작한다. 이미 있으면 그대로 둔다. 색인이 있으면(채우는 중 포함) true.
pub fn ensure(folder: &Folder) -> bool {
    let mut all = live();
    if all.iter().any(|kept| same(kept, folder)) {
        return true;
    }
    all.retain(|kept| kept.0 != folder.path); // 제외 목록이 달라진 옛 색인
    match Live::start_excluding(&folder.path, DEFAULT_CAPACITY, &folder.exclude) {
        Some(index) => {
            all.push((folder.path.clone(), folder.exclude.clone(), index));
            true
        }
        None => false,
    }
}

/// 하위 폴더를 포함하는 폴더가 한도를 넘는지 백그라운드에서 확인하고, 넘으면 색인을 채우기 시작한다.
/// 앱을 켤 때와 설정을 바꾼 뒤에 불러, 첫 호출 전에 색인이 준비되게 한다.
pub fn warm(folders: Vec<Folder>) {
    keep_only(&folders);
    let pending: Vec<Folder> = {
        let all = live();
        folders.into_iter().filter(|f| f.recursive && !all.iter().any(|kept| same(kept, f))).collect()
    };
    if pending.is_empty() {
        return;
    }
    let spawned = std::thread::Builder::new().name("recentify-warm".into()).spawn(move || {
        for f in pending {
            // 한도를 넘는지만 센다. 여기서 파일 항목을 만들었다 버리면 그만큼이 대기 메모리로 남는다.
            if exceeds_limits(&f.path, TreeLimits::default(), &f.exclude).is_ok_and(|over| over) {
                ensure(&f);
            }
        }
    });
    drop(spawned); // 스레드를 못 만들면 첫 호출 때 색인을 시작한다
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::time::{Duration, Instant};

    fn eventually(what: &str, mut check: impl FnMut() -> bool) {
        let start = Instant::now();
        while !check() {
            assert!(start.elapsed() < Duration::from_secs(30), "timed out waiting for: {what}");
            std::thread::sleep(Duration::from_millis(25));
        }
    }

    /// 색인 보관소는 프로세스에 하나라서 한 테스트에서 차례로 확인한다. 창은 띄우지 않는다.
    #[test]
    fn only_folders_over_the_limit_get_an_index() {
        let root = std::env::temp_dir().join(format!("recentify-indexer-{}", std::process::id()));
        let (small, big) = (root.join("small"), root.join("big"));
        std::fs::create_dir_all(small.join("sub")).unwrap();
        std::fs::write(small.join("sub/a.txt"), "x").unwrap();
        let over = TreeLimits::default().max_dirs + 50;
        for i in 0..over {
            std::fs::create_dir_all(big.join(format!("d{:02}/e{i:04}", i % 40))).unwrap();
        }
        let deep = big.join("d07/e0007/x/y/z/w/v/u/t/s");
        std::fs::create_dir_all(&deep).unwrap();
        std::fs::write(deep.join("deep.txt"), "x").unwrap();
        let folders = vec![Folder::tree(&small), Folder::tree(&big), Folder::flat(&root)];

        // 한도 안의 폴더와 바로 아래만 보는 폴더에는 색인을 만들지 않는다.
        warm(folders.clone());
        eventually("index of the big folder", || snapshot(1, &folders[1]).is_some());
        assert!(snapshot(0, &folders[0]).is_none() && snapshot(2, &folders[2]).is_none());
        assert_eq!(live().len(), 1);

        // 깊이 한도보다 깊은 파일도 색인에는 있고, 새로 만든 파일은 다음 조회에 나온다.
        let names = || -> Vec<String> { snapshot(1, &folders[1]).unwrap().into_iter().map(|e| e.name).collect() };
        assert_eq!(names(), ["deep.txt"]);
        std::fs::write(deep.join("fresh.txt"), "x").unwrap();
        eventually("fresh file", || names().iter().any(|n| n == "fresh.txt"));

        // 이미 있는 색인은 다시 만들지 않는다. 하위 폴더 포함을 끄거나 등록을 해제하면 버린다.
        assert!(ensure(&folders[1]));
        assert_eq!(live().len(), 1);
        keep_only(&[Folder::flat(&big)]);
        assert!(live().is_empty() && snapshot(1, &folders[1]).is_none());
        let _ = std::fs::remove_dir_all(&root);
    }
}
