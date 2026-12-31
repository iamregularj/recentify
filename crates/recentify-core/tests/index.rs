//! 큰 폴더 색인 테스트. 테스트마다 전용 임시 폴더를 만들고 끝나면 지운다.

use recentify_core::index::{Change, RecentIndex};
use recentify_core::scan::{now, probe, probe_portable, scan_tree, walk, Probe, TreeLimits, Walked};
use recentify_core::{collect_folders_with, Entry, Folder, SortKey};
use std::collections::BTreeSet;
use std::fs;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicUsize, Ordering};

struct Sandbox(PathBuf);

impl Sandbox {
    fn new() -> Sandbox {
        static N: AtomicUsize = AtomicUsize::new(0);
        let p = std::env::temp_dir().join(format!(
            "recentify-index-{}-{}",
            std::process::id(),
            N.fetch_add(1, Ordering::SeqCst)
        ));
        fs::create_dir_all(&p).unwrap();
        Sandbox(p)
    }
    fn root(&self) -> &Path {
        &self.0
    }
    fn file(&self, rel: &str) -> String {
        let p = self.0.join(rel);
        fs::create_dir_all(p.parent().unwrap()).unwrap();
        fs::write(&p, "x").unwrap();
        p.to_str().unwrap().to_string()
    }
    fn path(&self, rel: &str) -> String {
        self.0.join(rel).to_str().unwrap().to_string()
    }
}

impl Drop for Sandbox {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}

fn entry(path: &str, t: i64) -> Entry {
    Entry {
        path: path.to_string(),
        name: path.rsplit('/').next().unwrap().to_string(),
        folder: 0,
        added: Some(t),
        modified: None,
        file_id: None,
    }
}

fn paths(index: &RecentIndex) -> BTreeSet<String> {
    index.snapshot(0).into_iter().map(|e| e.path).collect()
}

fn rel(sb: &Sandbox, index: &RecentIndex) -> Vec<String> {
    let root = format!("{}/", sb.root().to_str().unwrap());
    paths(index).into_iter().map(|p| p.strip_prefix(&root).unwrap().to_string()).collect()
}

#[test]
fn index_keeps_only_the_most_recent() {
    let mut index = RecentIndex::new(Path::new("/r"), 10).unwrap();
    for t in 0..100 {
        index.offer(entry(&format!("/r/f{t:03}"), t));
    }
    index.trim();
    assert!(index.is_capped());
    let kept = paths(&index);
    assert_eq!(kept.len(), 10);
    assert!(kept.contains("/r/f099") && kept.contains("/r/f090") && !kept.contains("/r/f089"));

    // 잘라 낸 시각보다 이른 파일은 받지 않고, 더 늦은 파일은 받는다.
    index.offer(entry("/r/old", 5));
    index.offer(entry("/r/new", 500));
    assert!(!paths(&index).contains("/r/old"));
    assert!(paths(&index).contains("/r/new"));

    // 이미 있던 파일의 시각이 잘라 낸 시각보다 이르게 바뀌면 뺀다.
    index.offer(entry("/r/f099", 1));
    assert!(!paths(&index).contains("/r/f099"));

    // 등록 폴더 번호는 꺼낼 때 붙인다.
    assert!(index.snapshot(3).iter().all(|e| e.folder == 3));
}

#[test]
fn changes_add_update_and_remove_files() {
    let sb = Sandbox::new();
    let mut index = RecentIndex::new(sb.root(), 100).unwrap();

    let deep = sb.file("a/b/c/d/e/f/g/h/i/j/deep.md");
    index.apply(&deep, Change::File);
    assert_eq!(rel(&sb, &index), ["a/b/c/d/e/f/g/h/i/j/deep.md"]);
    let before = index.snapshot(0)[0].modified;

    std::thread::sleep(std::time::Duration::from_millis(60));
    fs::write(&deep, "changed in place").unwrap();
    index.apply(&deep, Change::File);
    assert!(index.snapshot(0)[0].modified > before);

    fs::remove_file(&deep).unwrap();
    index.apply(&deep, Change::File);
    assert!(index.is_empty());

    // 등록한 폴더 밖의 경로와 등록한 폴더 자신은 무시한다.
    index.apply("/somewhere/else.txt", Change::File);
    index.apply(&sb.path(""), Change::Dir);
    assert!(index.is_empty());
}

#[test]
fn changes_follow_the_same_exclusions_as_the_scan() {
    let sb = Sandbox::new();
    let mut index = RecentIndex::new(sb.root(), 100).unwrap();
    for noise in [
        "node_modules/pkg/index.js",
        "src/.cache/blob.bin",
        "src/.hidden.txt",
        "src/movie.mp4.part",
        "App.app/Contents/Info.plist",
        "web/node_modules/x/y.js",
    ] {
        index.apply(&sb.file(noise), Change::File);
    }
    assert!(index.is_empty(), "{:?}", rel(&sb, &index));

    // 캐시 표시가 있는 폴더는 그 아래 전체를 올리지 않는다.
    sb.file("target/CACHEDIR.TAG");
    index.apply(&sb.file("target/debug/build.log"), Change::File);
    assert!(index.is_empty());

    // 파일이 먼저 생기고 캐시 표시가 나중에 생겨도, 표시가 생기는 순간 그 폴더의 파일을 뺀다.
    let early = sb.file("out/cache/a.bin");
    index.apply(&early, Change::File);
    assert_eq!(rel(&sb, &index), ["out/cache/a.bin"]);
    let tag = sb.file("out/CACHEDIR.TAG");
    index.apply(&tag, Change::File);
    assert!(index.is_empty());
    index.apply(&sb.file("out/cache/b.bin"), Change::File);
    assert!(index.is_empty());

    // 심볼릭 링크는 파일로 올리지 않고, 링크로 연결된 폴더 아래도 올리지 않는다.
    let real = sb.file("docs/real.md");
    std::os::unix::fs::symlink(&real, sb.path("docs/link.md")).unwrap();
    std::os::unix::fs::symlink(sb.path("docs"), sb.path("alias")).unwrap();
    index.apply(&sb.path("docs/link.md"), Change::File);
    index.apply(&sb.path("alias/real.md"), Change::File);
    index.apply(&real, Change::File);
    assert_eq!(rel(&sb, &index), ["docs/real.md"]);
}

#[test]
fn moved_and_removed_folders() {
    let sb = Sandbox::new();
    let mut index = RecentIndex::new(sb.root(), 100).unwrap();
    let outside = Sandbox::new();
    outside.file("pack/one.txt");
    outside.file("pack/sub/two.txt");
    outside.file("pack/node_modules/dep/three.js");

    // 밖에서 옮겨 온 폴더: 안의 파일은 따로 알림이 오지 않으므로 폴더를 읽어 넣는다.
    fs::rename(outside.path("pack"), sb.path("pack")).unwrap();
    index.apply(&sb.path("pack"), Change::DirMoved);
    assert_eq!(rel(&sb, &index), ["pack/one.txt", "pack/sub/two.txt"]);

    // 이름을 바꾸면 옛 경로의 파일은 빠지고 새 경로로 들어온다.
    fs::rename(sb.path("pack"), sb.path("renamed")).unwrap();
    index.apply(&sb.path("pack"), Change::DirMoved);
    index.apply(&sb.path("renamed"), Change::DirMoved);
    assert_eq!(rel(&sb, &index), ["renamed/one.txt", "renamed/sub/two.txt"]);

    // 이름만으로 제외되는 폴더로 바뀌면 올리지 않는다.
    fs::rename(sb.path("renamed"), sb.path("node_modules")).unwrap();
    index.apply(&sb.path("renamed"), Change::DirMoved);
    index.apply(&sb.path("node_modules"), Change::DirMoved);
    assert!(index.is_empty());

    // 폴더가 없어지면 그 아래 파일을 모두 뺀다. 이름이 그 폴더로 시작하는 다른 폴더는 그대로 둔다.
    let keep = sb.file("gone-not/keep.txt");
    let lost = sb.file("gone/lost.txt");
    index.apply(&keep, Change::File);
    index.apply(&lost, Change::File);
    fs::remove_dir_all(sb.path("gone")).unwrap();
    index.apply(&sb.path("gone"), Change::Dir);
    assert_eq!(rel(&sb, &index), ["gone-not/keep.txt"]);
}

#[test]
fn walk_streams_the_same_files_as_the_scan() {
    let sb = Sandbox::new();
    for i in 0..2_500 {
        sb.file(&format!("big/f{i:04}.txt")); // 한 묶음보다 많은 디렉터리
    }
    for rel in [
        "top.txt",
        "a/one.txt",
        "a/b/two.txt",
        "a/b/c/d/e/f/g/h/i/j/k/deep.txt",
        "a/node_modules/dep/x.js",
        "a/.git/config",
        "cache/CACHEDIR.TAG",
        "cache/inner/blob.bin",
    ] {
        sb.file(rel);
    }
    let mut walked = BTreeSet::new();
    let mut batches = 0;
    let mut largest = 0;
    walk(sb.root(), 0, &mut |step| {
        match step {
            Walked::Files(files) => {
                batches += 1;
                largest = largest.max(files.len());
                walked.extend(files.drain(..).map(|e| e.path));
            }
            Walked::Discard(dir) => walked.retain(|p: &String| !p.starts_with(dir)),
        }
        Some(i64::MIN)
    })
    .unwrap();
    let limits = TreeLimits { max_depth: 64, max_dirs: 100_000, threads: 1 };
    let scanned: BTreeSet<String> =
        scan_tree(sb.root(), 0, limits).unwrap().entries.into_iter().map(|e| e.path).collect();
    assert_eq!(walked, scanned);
    assert_eq!(walked.len(), 2_504);
    assert!(largest < 2_500, "a big directory must arrive in several batches, got one of {largest}");
    assert!(batches > 3);

    // 멈추라고 하면 더 읽지 않는다.
    let mut seen = 0;
    walk(sb.root(), 0, &mut |_| {
        seen += 1;
        None
    })
    .unwrap();
    assert_eq!(seen, 1);

    // 시각을 알려 주면 그보다 이른 파일은 다음 디렉터리부터 넘어오지 않는다. 캐시 폴더는 그래도 걸러 낸다.
    let mut late = Vec::new();
    walk(sb.root(), 0, &mut |step| {
        if let Walked::Files(files) = step {
            late.extend(files.drain(..).map(|e| e.name));
        }
        Some(i64::MAX)
    })
    .unwrap();
    late.retain(|n| n != "CACHEDIR.TAG");
    assert_eq!(late, ["top.txt"]);
}

#[test]
fn collect_uses_an_index_in_place_of_reading_the_folder() {
    let sb = Sandbox::new();
    sb.file("big/shallow.txt");
    sb.file("big/inner/also-registered.txt");
    sb.file("flat/plain.txt");
    let big = sb.root().join("big");
    let folders = [Folder::tree(&big), Folder::flat(big.join("inner")), Folder::flat(sb.root().join("flat"))];
    let mut asked = Vec::new();
    let from_index = |i: usize| {
        // 색인에는 깊은 곳의 파일이 있고, 디스크에서 지금 읽으면 나올 shallow.txt는 없다고 하자.
        vec![
            entry(&sb.path("big/deep/in/the/tree.txt"), 30),
            Entry { folder: i, ..entry(&sb.path("big/inner/also-registered.txt"), 20) },
        ]
    };
    let got = collect_folders_with(&folders, SortKey::Activity, now(), TreeLimits::default(), &mut |i, f| {
        asked.push(f.path.clone());
        Some(from_index(i))
    });
    // 하위 폴더를 포함하는 폴더에만 묻고, 받은 목록을 그대로 쓴다.
    assert_eq!(asked, std::slice::from_ref(&big));
    let mut names: Vec<(&str, usize)> = got.entries.iter().map(|e| (e.name.as_str(), e.folder)).collect();
    names.sort_unstable();
    // 따로 등록한 안쪽 폴더의 파일은 한 번만, 안쪽 폴더 소속으로 나온다.
    assert_eq!(names, [("also-registered.txt", 1), ("plain.txt", 2), ("tree.txt", 0)]);
    assert!(got.truncated.is_empty() && got.failures.is_empty());

    // 색인이 없다고 하면 평소처럼 폴더를 읽는다.
    let got = collect_folders_with(&folders, SortKey::Activity, now(), TreeLimits::default(), &mut |_, _| None);
    assert_eq!(got.entries.len(), 3);
    assert!(got.entries.iter().any(|e| e.name == "shallow.txt"));
}

#[test]
fn probe_agrees_with_the_portable_probe() {
    let sb = Sandbox::new();
    let file = sb.file("dir/note.md");
    let strip = |p: Probe| match p {
        // 표준 라이브러리로는 ‘추가된 날짜’를 읽을 수 없다.
        Probe::File(e) => Probe::File(Entry { added: None, ..e }),
        other => other,
    };
    for path in
        [file.clone(), sb.path("dir"), sb.path("missing.txt"), sb.path("dir/note.md/under"), sb.file("dir/.hidden")]
    {
        assert_eq!(strip(probe(&path, 2)), strip(probe_portable(&path, 2)), "{path}");
    }
    assert!(matches!(probe(&file, 2), Probe::File(e) if e.path == file && e.name == "note.md" && e.folder == 2));
    assert_eq!(probe(&sb.path("dir"), 0), Probe::Dir { hidden: false });
    assert_eq!(probe(&sb.path("missing.txt"), 0), Probe::Gone);
}

/// 사용자가 제외한 하위 폴더: 그 폴더와 아래는 읽지 않고, 이름이 같은 다른 폴더는 그대로 둔다.
#[test]
fn user_excluded_subfolders_are_skipped_everywhere() {
    use recentify_core::scan::{scan_tree_excluding, walk_excluding};
    let sb = Sandbox::new();
    for f in ["keep/a.md", "logs/x.log", "logs/deep/y.log", "src/logs/z.md", "build/out/o.bin", "build/keep.txt"] {
        sb.file(f);
    }
    let exclude = ["logs".to_string(), "build/out".to_string()];
    let strip = |paths: Vec<String>| -> Vec<String> {
        let root = format!("{}/", sb.root().to_str().unwrap());
        let mut v: Vec<String> = paths.into_iter().map(|p| p.strip_prefix(&root).unwrap().to_string()).collect();
        v.sort();
        v
    };
    let kept = ["build/keep.txt", "keep/a.md", "src/logs/z.md"];

    // 한 층씩 읽는 쪽
    let tree = scan_tree_excluding(sb.root(), 0, TreeLimits::default(), &exclude).unwrap();
    assert_eq!(strip(tree.entries.into_iter().map(|e| e.path).collect()), kept);

    // 끝까지 걷는 쪽(큰 폴더의 색인을 채울 때)
    let mut walked = Vec::new();
    walk_excluding(sb.root(), 0, &exclude, &mut |step| {
        if let Walked::Files(batch) = step {
            walked.extend(batch.iter().map(|e| e.path.clone()));
        }
        Some(i64::MIN)
    })
    .unwrap();
    assert_eq!(strip(walked), kept);

    // 제외한 폴더는 읽지 않으므로 디렉터리 한도에도 세지 않는다.
    let tight = TreeLimits { max_dirs: 5, ..TreeLimits::default() };
    assert!(scan_tree(sb.root(), 0, tight).unwrap().truncated);
    assert!(!scan_tree_excluding(sb.root(), 0, tight, &exclude).unwrap().truncated);

    // 등록한 폴더의 설정으로 읽을 때도 같다. 제외한 폴더를 따로 등록하면 그 폴더의 파일은 나온다.
    let mut folder = Folder::tree(sb.root());
    folder.exclude = exclude.to_vec();
    let got =
        collect_folders_with(&[folder.clone()], SortKey::Activity, now(), TreeLimits::default(), &mut |_, _| None);
    assert_eq!(strip(got.entries.into_iter().map(|e| e.path).collect()), kept);
    let both = [folder, Folder::tree(sb.root().join("logs"))];
    let got = collect_folders_with(&both, SortKey::Activity, now(), TreeLimits::default(), &mut |_, _| None);
    assert_eq!(
        strip(got.entries.into_iter().map(|e| e.path).collect()),
        ["build/keep.txt", "keep/a.md", "logs/deep/y.log", "logs/x.log", "src/logs/z.md"]
    );

    // 색인에 들어오는 변경: 제외한 폴더와 그 아래에서 온 것은 받지 않는다.
    let mut index = RecentIndex::new(sb.root(), 100).unwrap().excluding(&exclude);
    for f in ["logs/x.log", "logs/deep/y.log", "build/out/o.bin", "src/logs/z.md", "build/keep.txt"] {
        index.apply(&sb.path(f), Change::File);
    }
    index.apply(&sb.path("logs"), Change::DirMoved);
    index.apply(&sb.path("build"), Change::DirMoved);
    assert_eq!(rel(&sb, &index), ["build/keep.txt", "src/logs/z.md"]);
}

#[cfg(target_os = "macos")]
mod live {
    use super::*;
    use recentify_core::live::Live;
    use std::time::{Duration, Instant};

    fn eventually(what: &str, mut check: impl FnMut() -> bool) {
        let start = Instant::now();
        while !check() {
            assert!(start.elapsed() < Duration::from_secs(20), "timed out waiting for: {what}");
            std::thread::sleep(Duration::from_millis(20));
        }
    }

    fn names(live: &Live) -> BTreeSet<String> {
        live.snapshot(0).map(|s| s.entries.into_iter().map(|e| e.name).collect()).unwrap_or_default()
    }

    /// 색인이 버린 파일도, 그 자리를 밀어낸 파일이 지워지면 다시 나와야 한다.
    #[test]
    fn live_index_refills_after_a_mass_delete() {
        let sb = Sandbox::new();
        for i in 0..30 {
            sb.file(&format!("src/old{i}.txt"));
        }
        let live = Live::start(sb.root(), 10).unwrap();
        eventually("first fill", || live.is_ready());
        for i in 0..40 {
            sb.file(&format!("out/gen{i}.txt"));
        }
        eventually("generated files", || names(&live).iter().any(|n| n.contains("gen39")));
        fs::remove_dir_all(sb.path("out")).unwrap();
        eventually("generated files gone", || !names(&live).iter().any(|n| n.contains("gen")));
        eventually("older files back", || names(&live).len() >= 10);
    }

    /// 색인 중인 폴더 안으로 깊은 폴더를 옮겨 오면, 옮길 때 읽는 한도보다 깊은 파일도 결국 나와야 한다.
    #[test]
    fn live_index_reads_a_moved_in_deep_folder_to_the_end() {
        let sb = Sandbox::new();
        sb.file("top.md");
        let outside = Sandbox::new();
        outside.file("pack/a/b/c/d/e/f/g/h/i/j/deep.md");
        outside.file("pack/near.md");
        let live = Live::start(sb.root(), 100).unwrap();
        eventually("first fill", || live.is_ready());
        fs::rename(outside.path("pack"), sb.path("pack")).unwrap();
        eventually("shallow file of the moved folder", || names(&live).contains("near.md"));
        eventually("deep file of the moved folder", || names(&live).contains("deep.md"));
    }

    #[test]
    fn live_index_fills_then_follows_changes() {
        let sb = Sandbox::new();
        sb.file("a/b/c/d/e/f/g/h/i/j/deep.md");
        sb.file("top.md");
        sb.file("node_modules/dep/x.js");
        let live = Live::start(sb.root(), 100).unwrap();
        eventually("first fill", || live.is_ready());
        assert_eq!(names(&live), BTreeSet::from(["deep.md".to_string(), "top.md".to_string()]));

        // 경로는 등록한 표기를 쓴다(임시 폴더의 실제 경로는 /private로 시작한다).
        let root = format!("{}/", sb.root().to_str().unwrap());
        assert!(live.snapshot(0).unwrap().entries.iter().all(|e| e.path.starts_with(&root)));

        // 깊은 곳에 새 파일이 생기면 따로 기다리지 않아도 다음 조회에 나온다.
        let fresh = sb.file("a/b/c/d/e/f/g/h/i/j/fresh.md");
        eventually("new deep file", || names(&live).contains("fresh.md"));

        // 제자리에서 고친 파일은 시각이 갱신된다.
        let old = live.snapshot(0).unwrap().entries.into_iter().find(|e| e.name == "top.md").unwrap();
        std::thread::sleep(Duration::from_millis(60));
        fs::write(sb.path("top.md"), "edited").unwrap();
        eventually("in-place edit", || {
            live.snapshot(0).unwrap().entries.iter().any(|e| e.name == "top.md" && e.modified > old.modified)
        });

        // 지운 파일과 제외 대상은 나오지 않는다.
        fs::remove_file(&fresh).unwrap();
        sb.file("node_modules/dep/y.js");
        sb.file("a/keep.md");
        eventually("delete and add", || {
            let n = names(&live);
            !n.contains("fresh.md") && n.contains("keep.md")
        });
        assert!(!names(&live).contains("y.js"));

        // 등록한 폴더가 없어지면 색인을 내주지 않는다. 호출하는 쪽은 평소처럼 폴더를 읽고 실패를 알린다.
        fs::remove_dir_all(sb.root()).unwrap();
        assert!(live.snapshot(0).is_none());
    }

    #[test]
    fn live_index_leaves_out_user_excluded_subfolders() {
        let sb = Sandbox::new();
        sb.file("keep/a.md");
        sb.file("logs/old.log");
        let live = Live::start_excluding(sb.root(), 100, &["logs".to_string()]).unwrap();
        eventually("first fill", || live.is_ready());
        assert_eq!(names(&live), BTreeSet::from(["a.md".to_string()]));

        // 제외한 폴더에 새 파일이 생겨도 나오지 않는다. 뒤에 만든 다른 파일이 보일 때까지 기다려 확인한다.
        sb.file("logs/new.log");
        sb.file("logs/deep/more.log");
        sb.file("keep/b.md");
        eventually("later file", || names(&live).contains("b.md"));
        assert_eq!(names(&live), BTreeSet::from(["a.md".to_string(), "b.md".to_string()]));
    }

    #[test]
    fn live_index_reports_when_it_is_capped() {
        let sb = Sandbox::new();
        for i in 0..40 {
            sb.file(&format!("d{}/f{i:02}.txt", i % 4));
        }
        let live = Live::start(sb.root(), 10).unwrap();
        eventually("first fill", || live.is_ready());
        let snap = live.snapshot(0).unwrap();
        assert!(snap.capped);
        assert!(snap.entries.len() >= 10 && snap.entries.len() < 40);
    }
}
