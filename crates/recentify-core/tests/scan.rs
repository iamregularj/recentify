//! 실제 파일 시스템 테스트. 테스트마다 전용 임시 폴더를 만들고 끝나면 지운다.

use recentify_core::order::SortKey;
use recentify_core::registry::deduplicated;
use recentify_core::scan::{collect, now, scan, scan_portable, ScanError};
use std::fs;
use std::os::unix::fs::{symlink, PermissionsExt};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicUsize, Ordering};
use std::time::{Duration, SystemTime};

struct Sandbox(PathBuf);

impl Sandbox {
    fn new() -> Sandbox {
        static N: AtomicUsize = AtomicUsize::new(0);
        let p = std::env::temp_dir().join(format!(
            "recentify-test-{}-{}",
            std::process::id(),
            N.fetch_add(1, Ordering::SeqCst)
        ));
        fs::create_dir_all(&p).unwrap();
        Sandbox(p)
    }
    fn dir(&self, name: &str) -> PathBuf {
        let p = self.0.join(name);
        fs::create_dir_all(&p).unwrap();
        p
    }
    fn file(&self, dir: &Path, name: &str, text: &str) -> PathBuf {
        let p = dir.join(name);
        fs::write(&p, text).unwrap();
        p
    }
}

impl Drop for Sandbox {
    fn drop(&mut self) {
        fn unlock(p: &Path) {
            let _ = fs::set_permissions(p, fs::Permissions::from_mode(0o755));
            if let Ok(rd) = fs::read_dir(p) {
                for e in rd.flatten() {
                    if e.file_type().map(|t| t.is_dir()).unwrap_or(false) {
                        unlock(&e.path());
                    }
                }
            }
        }
        unlock(&self.0);
        let _ = fs::remove_dir_all(&self.0);
    }
}

fn names(v: &[recentify_core::Entry]) -> Vec<&str> {
    v.iter().map(|e| e.name.as_str()).collect()
}

/// 시각이 확실히 달라지도록 기다린다. APFS는 1초보다 세밀하게 기록한다.
fn tick() {
    std::thread::sleep(Duration::from_millis(60));
}

fn set_hidden(p: &Path) {
    let st = std::process::Command::new("chflags").arg("hidden").arg(p).status().unwrap();
    assert!(st.success());
}

#[test]
fn only_top_level_regular_files_once() {
    let b = Sandbox::new();
    let a = b.dir("a");
    b.file(&a, "keep.pdf", "x");
    b.file(&a, "한글 이름 \"따옴표\".txt", "x");
    b.file(&a, ".hidden", "x");
    b.file(&a, "movie.mp4.download", "x");
    b.file(&a, "x.crdownload", "x");
    b.file(&a, "y.part", "x");
    let sub = b.dir("a/sub");
    b.file(&sub, "nested.pdf", "x");
    symlink(a.join("keep.pdf"), a.join("link.pdf")).unwrap();
    let flagged = b.file(&a, "flagged.txt", "x");
    set_hidden(&flagged);
    let alias = b.0.join("a-alias");
    symlink(&a, &alias).unwrap();

    let folders = deduplicated(&[a.clone(), alias, a.join("."), a.join("sub/.."), a.clone()]);
    assert_eq!(folders, std::slice::from_ref(&a));

    let r = collect(&folders, SortKey::Activity, now());
    assert!(r.failures.is_empty());
    let mut got = names(&r.entries);
    got.sort();
    assert_eq!(got, ["keep.pdf", "한글 이름 \"따옴표\".txt"]);
    for e in &r.entries {
        assert!(e.path.starts_with('/') && e.path.ends_with(&e.name));
        assert!(e.added.is_some() && e.modified.is_some() && e.file_id.is_some());
    }
}

#[test]
fn three_sort_keys_on_real_files() {
    let b = Sandbox::new();
    let (x, y, z, staging) = (b.dir("x"), b.dir("y"), b.dir("z"), b.dir("staging"));
    let old = b.file(&staging, "data.csv", "old");
    let long_ago = SystemTime::UNIX_EPOCH + Duration::from_secs(1_000_000_000);
    fs::File::options().write(true).open(&old).unwrap().set_modified(long_ago).unwrap();

    b.file(&z, "old.txt", "z"); // t0
    tick();
    let first = b.file(&x, "data.csv", "first"); // t1
    tick();
    fs::rename(&old, y.join("data.csv")).unwrap(); // t2: 옛 수정 시각을 가진 파일을 옮겨 넣음
    tick();
    fs::write(&first, "edited").unwrap(); // t3: 먼저 넣은 파일을 수정

    let folders = [x.clone(), y.clone(), z.clone()];
    let p = |d: &Path, n: &str| format!("{}/{}", d.display(), n);
    let paths = |key| collect(&folders, key, now()).entries.into_iter().map(|e| e.path).collect::<Vec<_>>();
    assert_eq!(paths(SortKey::Activity), [p(&x, "data.csv"), p(&y, "data.csv"), p(&z, "old.txt")]);
    assert_eq!(paths(SortKey::Added), [p(&y, "data.csv"), p(&x, "data.csv"), p(&z, "old.txt")]);
    assert_eq!(paths(SortKey::Modified), [p(&x, "data.csv"), p(&z, "old.txt"), p(&y, "data.csv")]);
}

#[test]
fn reflects_additions_and_deletions() {
    let b = Sandbox::new();
    let a = b.dir("a");
    let gone = b.file(&a, "gone.txt", "x");
    b.file(&a, "stay.txt", "x");
    assert_eq!(collect(std::slice::from_ref(&a), SortKey::Activity, now()).entries.len(), 2);
    tick();
    fs::remove_file(gone).unwrap();
    b.file(&a, "new.txt", "x");
    assert_eq!(names(&collect(&[a], SortKey::Activity, now()).entries), ["new.txt", "stay.txt"]);
}

#[test]
fn failures_stay_with_their_folder() {
    let b = Sandbox::new();
    let ok = b.dir("ok");
    let locked = b.dir("locked");
    b.file(&ok, "a.txt", "x");
    b.file(&locked, "secret.txt", "x");
    fs::set_permissions(&locked, fs::Permissions::from_mode(0o000)).unwrap();
    let plain = b.file(&b.0, "plain.txt", "x");
    let missing = b.0.join("missing");

    let r = collect(&[ok, locked.clone(), missing.clone(), plain.clone()], SortKey::Activity, now());
    assert_eq!(names(&r.entries), ["a.txt"]);
    assert_eq!(r.failures, [(1, ScanError::PermissionDenied), (2, ScanError::NotFound), (3, ScanError::NotADirectory)]);
    // 표준 라이브러리 구현도 같은 오류를 낸다.
    assert_eq!(scan_portable(&locked, 0), Err(ScanError::PermissionDenied));
    assert_eq!(scan_portable(&missing, 0), Err(ScanError::NotFound));
    assert_eq!(scan_portable(&plain, 0), Err(ScanError::NotADirectory));
}

#[test]
fn empty_folder_is_not_a_failure() {
    let b = Sandbox::new();
    let r = collect(&[b.dir("empty")], SortKey::Activity, now());
    assert!(r.entries.is_empty() && r.failures.is_empty());
}

/// getattrlistbulk 레이아웃 검증: 이름, 수정 시각, 파일 ID가 표준 라이브러리 값과 같아야 한다.
#[test]
fn bulk_matches_portable() {
    let b = Sandbox::new();
    let a = b.dir("a");
    for i in 0..300 {
        b.file(&a, &format!("파일 {i} \"q\".txt"), "x");
    }
    b.file(&a, "\u{1100}\u{1161}.pdf", "x");
    b.file(&a, ".hidden", "x");
    b.file(&a, "z.part", "x");
    b.dir("a/sub");
    symlink(a.join("파일 1 \"q\".txt"), a.join("ln")).unwrap();
    set_hidden(&b.file(&a, "flagged", "x"));

    let mut fast = scan(&a, 7).unwrap();
    let mut slow = scan_portable(&a, 7).unwrap();
    fast.sort_by(|p, q| p.path.cmp(&q.path));
    slow.sort_by(|p, q| p.path.cmp(&q.path));
    assert_eq!(fast.len(), 301);
    assert_eq!(fast.len(), slow.len());
    for (f, s) in fast.iter().zip(&slow) {
        assert_eq!(
            (&f.path, &f.name, f.folder, f.modified, f.file_id),
            (&s.path, &s.name, s.folder, s.modified, s.file_id)
        );
        assert!(f.added.is_some());
    }
}

#[test]
fn paths_keep_registered_spelling() {
    // /tmp → /private/tmp 같은 상위 심볼릭 링크를 풀지 않고 등록한 표기를 쓴다.
    let b = Sandbox::new();
    let real = b.dir("real");
    b.file(&real, "f.txt", "x");
    let alias = b.0.join("alias");
    symlink(&real, &alias).unwrap();
    let r = collect(&[alias.join("./")], SortKey::Activity, now());
    assert_eq!(r.entries[0].path, format!("{}/f.txt", alias.display()));
}

// ── 하위 폴더 포함 ─────────────────────────────────────────

use recentify_core::scan::{collect_folders, scan_tree, Folder, TreeLimits};

fn rel<'a>(root: &Path, v: &'a [recentify_core::Entry]) -> Vec<&'a str> {
    let base = format!("{}/", root.to_str().unwrap());
    let mut out: Vec<&str> = v.iter().map(|e| e.path.strip_prefix(base.as_str()).unwrap()).collect();
    out.sort();
    out
}

#[test]
fn tree_includes_subfolders_and_skips_noise() {
    let b = Sandbox::new();
    let p = b.dir("proj");
    b.file(&p, "README.md", "x");
    b.file(&b.dir("proj/docs/specs"), "spec.md", "x");
    b.file(&b.dir("proj/out"), "report 최종.pdf", "x");
    // 들어가지 않는 폴더
    b.file(&b.dir("proj/.git/objects"), "pack", "x");
    b.file(&b.dir("proj/node_modules/pkg"), "index.js", "x");
    b.file(&b.dir("proj/web/node_modules/pkg"), "index.js", "x");
    b.file(&b.dir("proj/__pycache__"), "m.pyc", "x");
    b.file(&b.dir("proj/Tool.app/Contents"), "Info.plist", "x");
    b.file(&b.dir("proj/web"), "page.html", "x");
    let flagged = b.dir("proj/flagged");
    b.file(&flagged, "secret.txt", "x");
    set_hidden(&flagged);
    // 캐시 표시가 있는 폴더는 그 안의 파일과 하위 폴더를 모두 뺀다
    let target = b.dir("proj/target");
    b.file(&target, "CACHEDIR.TAG", "Signature: 8a477f597d28d172789f06886806bc55");
    b.file(&target, "top.bin", "x");
    b.file(&b.dir("proj/target/debug"), "app", "x");
    // 심볼릭 링크로 연결된 폴더는 따라가지 않는다(순환 방지)
    let outside = b.dir("outside");
    b.file(&outside, "elsewhere.txt", "x");
    symlink(&outside, p.join("linked")).unwrap();
    symlink(&p, p.join("docs/loop")).unwrap();
    // 하위 폴더의 숨김·임시 파일도 뺀다
    b.file(&p.join("docs"), ".DS_Store", "x");
    b.file(&p.join("out"), "big.zip.crdownload", "x");

    let t = scan_tree(&p, 0, TreeLimits::default()).unwrap();
    assert!(!t.truncated);
    assert_eq!(rel(&p, &t.entries), ["README.md", "docs/specs/spec.md", "out/report 최종.pdf", "web/page.html"]);
    for e in &t.entries {
        assert!(e.path.ends_with(&format!("/{}", e.name)), "name is the last path component");
    }

    // 하위 폴더 포함을 끄면 바로 아래 파일만
    let flat = collect_folders(&[Folder::flat(&p)], SortKey::Activity, now(), TreeLimits::default());
    assert_eq!(names(&flat.entries), ["README.md"]);
}

#[test]
fn registered_cache_folder_is_still_listed() {
    // 사용자가 직접 등록한 폴더는 캐시 표시가 있어도 읽는다. 표시는 하위 폴더를 건너뛸 때만 쓴다.
    let b = Sandbox::new();
    let t = b.dir("target");
    b.file(&t, "CACHEDIR.TAG", "x");
    b.file(&t, "out.bin", "x");
    let r = scan_tree(&t, 0, TreeLimits::default()).unwrap();
    assert_eq!(rel(&t, &r.entries), ["CACHEDIR.TAG", "out.bin"]);
}

/// 앱을 켤 때 쓰는 가벼운 판단(`exceeds_limits`)은 실제로 읽었을 때 한도에 걸리는지와 늘 같아야 한다.
#[test]
fn exceeds_limits_agrees_with_reading_the_tree() {
    use recentify_core::scan::{exceeds_limits, scan_tree_excluding};
    let b = Sandbox::new();
    let p = b.dir("big");
    b.file(&p, "0.txt", "x");
    for a in 0..6 {
        for c in 0..4 {
            b.file(&b.dir(&format!("big/d{a}/e{c}/f")), "x.txt", "x");
        }
    }
    b.file(&b.dir("big/cache"), "CACHEDIR.TAG", "x");
    b.file(&b.dir("big/cache/inner/more"), "y.bin", "x");
    b.file(&b.dir("big/skip/s1/s2"), "z.txt", "x");
    let exclude = ["skip".to_string()];
    for max_depth in 0..5 {
        for max_dirs in [1, 2, 7, 8, 9, 31, 32, 33, 56, 57, 58, 59, 100] {
            let limits = TreeLimits { max_depth, max_dirs, ..TreeLimits::default() };
            for ex in [&[][..], &exclude[..]] {
                let read = scan_tree_excluding(&p, 0, limits, ex).unwrap().truncated;
                assert_eq!(
                    exceeds_limits(&p, limits, ex).unwrap(),
                    read,
                    "depth {max_depth} dirs {max_dirs} exclude {}",
                    ex.len()
                );
            }
        }
    }
    assert!(exceeds_limits(&b.0.join("missing"), TreeLimits::default(), &[]).is_err());
}

#[test]
fn limits_keep_shallow_folders_and_report_truncation() {
    let b = Sandbox::new();
    let p = b.dir("deep");
    b.file(&p, "0.txt", "x");
    b.file(&b.dir("deep/a"), "1.txt", "x");
    b.file(&b.dir("deep/a/b"), "2.txt", "x");
    b.file(&b.dir("deep/a/b/c"), "3.txt", "x");
    b.file(&b.dir("deep/z"), "1z.txt", "x");

    let depth1 = scan_tree(&p, 0, TreeLimits { max_depth: 1, max_dirs: 100, ..TreeLimits::default() }).unwrap();
    assert!(depth1.truncated);
    assert_eq!(rel(&p, &depth1.entries), ["0.txt", "a/1.txt", "z/1z.txt"]);

    // 디렉터리 한도: 얕은 폴더부터, 이름순으로 읽는다. 등록 폴더 + a + z = 3개.
    let dirs3 = scan_tree(&p, 0, TreeLimits { max_depth: 8, max_dirs: 3, ..TreeLimits::default() }).unwrap();
    assert!(dirs3.truncated);
    assert_eq!(rel(&p, &dirs3.entries), ["0.txt", "a/1.txt", "z/1z.txt"]);

    let all = scan_tree(&p, 0, TreeLimits::default()).unwrap();
    assert!(!all.truncated);
    assert_eq!(all.entries.len(), 5);

    let c = collect_folders(
        &[Folder::tree(&p)],
        SortKey::Activity,
        now(),
        TreeLimits { max_depth: 1, max_dirs: 100, ..TreeLimits::default() },
    );
    assert_eq!(c.truncated, [0]);
}

#[test]
fn unreadable_subfolder_is_skipped_not_fatal() {
    let b = Sandbox::new();
    let p = b.dir("proj");
    b.file(&p, "ok.txt", "x");
    let locked = b.dir("proj/locked");
    b.file(&locked, "hidden-by-permission.txt", "x");
    fs::set_permissions(&locked, fs::Permissions::from_mode(0o000)).unwrap();
    let t = scan_tree(&p, 0, TreeLimits::default()).unwrap();
    assert_eq!(rel(&p, &t.entries), ["ok.txt"]);
    // 등록한 폴더 자체를 읽지 못하면 그 폴더의 실패로 남는다
    let c =
        collect_folders(&[Folder::tree(&locked), Folder::tree(&p)], SortKey::Activity, now(), TreeLimits::default());
    assert_eq!(c.failures, [(0, ScanError::PermissionDenied)]);
    assert_eq!(names(&c.entries), ["ok.txt"]);
}

#[test]
fn nested_registrations_list_each_file_once() {
    let b = Sandbox::new();
    let p = b.dir("proj");
    let docs = b.dir("proj/docs");
    b.file(&p, "top.txt", "x");
    b.file(&docs, "guide.md", "x");
    b.file(&b.dir("proj/docs/deep"), "note.md", "x");
    // 바깥 폴더는 하위 포함, 안쪽 폴더는 바로 아래만. 등록 순서와 무관해야 한다.
    for folders in [vec![Folder::tree(&p), Folder::flat(&docs)], vec![Folder::flat(&docs), Folder::tree(&p)]] {
        let inner = folders.iter().position(|f| !f.recursive).unwrap();
        let c = collect_folders(&folders, SortKey::Activity, now(), TreeLimits::default());
        let mut paths: Vec<&str> = c.entries.iter().map(|e| e.path.as_str()).collect();
        paths.sort();
        paths.dedup();
        assert_eq!(paths.len(), c.entries.len(), "no duplicates");
        assert_eq!(c.entries.len(), 3);
        // 더 구체적으로 등록한 폴더의 파일은 그 폴더 소속으로 나온다
        let guide = c.entries.iter().find(|e| e.name == "guide.md").unwrap();
        assert_eq!(guide.folder, inner);
        let note = c.entries.iter().find(|e| e.name == "note.md").unwrap();
        assert_eq!(note.folder, 1 - inner);
    }
}
