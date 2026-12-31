//! 폴더 열거. 등록한 폴더(와 설정에 따라 그 하위 폴더) 항목의 메타데이터만 읽고 파일 본문은 열지 않는다.

use crate::entry::{Entry, Nanos};
use crate::filter;
use crate::order::{self, SortKey};
use crate::registry;
use std::collections::HashSet;
use std::path::{Path, PathBuf};

#[cfg(target_os = "macos")]
mod macos;
mod portable;

pub use portable::{probe as probe_portable, scan_portable};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ScanError {
    NotFound,
    PermissionDenied,
    NotADirectory,
    Failed(i32),
}

impl ScanError {
    pub(crate) fn from_errno(code: i32) -> ScanError {
        match code {
            2 => ScanError::NotFound,              // ENOENT
            1 | 13 => ScanError::PermissionDenied, // EPERM, EACCES
            20 => ScanError::NotADirectory,        // ENOTDIR
            other => ScanError::Failed(other),
        }
    }

    pub(crate) fn from_io(e: &std::io::Error) -> ScanError {
        match e.raw_os_error() {
            Some(code) if cfg!(unix) => ScanError::from_errno(code),
            _ => match e.kind() {
                std::io::ErrorKind::NotFound => ScanError::NotFound,
                std::io::ErrorKind::PermissionDenied => ScanError::PermissionDenied,
                _ => ScanError::Failed(e.raw_os_error().unwrap_or(-1)),
            },
        }
    }
}

/// 폴더 경로를 표시·삽입용 접두어("/…/")로 만든다.
pub(crate) fn base_prefix(folder: &Path) -> Option<String> {
    let mut base = registry::normalize(folder).into_os_string().into_string().ok()?;
    if !base.ends_with('/') {
        base.push('/');
    }
    Some(base)
}

/// 이 플랫폼에서 가장 빠른 열거 방식으로 폴더 하나를 읽는다.
pub fn scan(folder: &Path, folder_index: usize) -> Result<Vec<Entry>, ScanError> {
    #[cfg(target_os = "macos")]
    {
        macos::scan_bulk(folder, folder_index)
    }
    #[cfg(not(target_os = "macos"))]
    {
        scan_portable(folder, folder_index)
    }
}

fn read_dir(
    base: &str,
    folder_index: usize,
    buf: &mut Vec<u8>,
    out: &mut Vec<Entry>,
    dirs: Option<&mut Vec<String>>,
) -> Result<(), ScanError> {
    #[cfg(target_os = "macos")]
    {
        macos::read_dir(base, folder_index, buf, out, dirs)
    }
    #[cfg(not(target_os = "macos"))]
    {
        portable::read_dir(base, folder_index, buf, out, dirs)
    }
}

/// 경로 하나를 확인한 결과.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Probe {
    /// 목록에 올릴 수 있는 일반 파일.
    File(Entry),
    Dir {
        hidden: bool,
    },
    /// 그 경로에 아무것도 없다.
    Gone,
    /// 있지만 목록에 올리지 않는다(숨김, 임시 파일, 링크, 읽을 수 없음 등).
    Skip,
}

/// 경로 하나의 메타데이터를 열거와 같은 규칙으로 읽는다. 심볼릭 링크는 따라가지 않는다.
pub fn probe(path: &str, folder_index: usize) -> Probe {
    #[cfg(target_os = "macos")]
    {
        macos::probe(path, folder_index)
    }
    #[cfg(not(target_os = "macos"))]
    {
        portable::probe(path, folder_index)
    }
}

/// 등록한 폴더 하나.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Folder {
    pub path: PathBuf,
    /// 하위 폴더의 파일도 포함한다.
    pub recursive: bool,
    /// 폴더 그룹(1~9). 팝업은 한 번에 한 그룹만 보여 준다.
    pub group: u8,
    /// 제외한 하위 폴더. 이 폴더 기준 상대 경로이고 `/`로 시작하거나 끝나지 않는다.
    pub exclude: Vec<String>,
}

impl Folder {
    pub fn flat(path: impl Into<PathBuf>) -> Folder {
        Folder { path: path.into(), recursive: false, group: 1, exclude: Vec::new() }
    }
    pub fn tree(path: impl Into<PathBuf>) -> Folder {
        Folder { path: path.into(), recursive: true, group: 1, exclude: Vec::new() }
    }
}

/// 하위 폴더를 포함할 때의 한도. 넘으면 얕은 폴더부터 읽은 만큼만 돌려준다.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct TreeLimits {
    /// 등록한 폴더를 0으로 센 깊이. 이보다 깊은 폴더는 읽지 않는다.
    pub max_depth: usize,
    /// 등록한 폴더 하나에서 읽는 디렉터리 수.
    pub max_dirs: usize,
    /// 한 층을 나눠 읽는 스레드 수. 1이면 나누지 않는다.
    pub threads: usize,
}

impl Default for TreeLimits {
    fn default() -> Self {
        let cores = std::thread::available_parallelism().map_or(1, |n| n.get());
        TreeLimits { max_depth: 8, max_dirs: 2_000, threads: cores.min(4) }
    }
}

#[derive(Debug, Default)]
pub struct Tree {
    pub entries: Vec<Entry>,
    /// 한도에 걸려 일부 하위 폴더를 읽지 않았다.
    pub truncated: bool,
}

/// 폴더와 그 하위 폴더를 얕은 곳부터 한 층씩 읽는다. 숨김 폴더, 의존성 폴더, 패키지, 캐시 표시가 있는 폴더,
/// 심볼릭 링크로 연결된 폴더에는 들어가지 않는다. 읽지 못한 하위 폴더는 건너뛴다.
pub fn scan_tree(folder: &Path, folder_index: usize, limits: TreeLimits) -> Result<Tree, ScanError> {
    scan_tree_excluding(folder, folder_index, limits, &[])
}

/// [`scan_tree`]와 같지만 사용자가 제외한 하위 폴더(`folder` 기준 상대 경로)에는 들어가지 않는다.
/// 제외한 폴더는 읽지 않으므로 디렉터리 한도에도 세지 않는다.
pub fn scan_tree_excluding(
    folder: &Path,
    folder_index: usize,
    limits: TreeLimits,
    exclude: &[String],
) -> Result<Tree, ScanError> {
    let root = base_prefix(folder).ok_or(ScanError::Failed(-1))?;
    let excluded = filter::Excluded::new(&root, exclude);
    let mut buf = Vec::new();
    let mut tree = Tree::default();
    let mut names = Vec::new();
    read_dir(&root, folder_index, &mut buf, &mut tree.entries, Some(&mut names))?;
    names.sort_unstable(); // 한도에 걸릴 때 어느 폴더까지 읽는지가 실행마다 같도록
    let mut level: Vec<String> =
        names.drain(..).map(|n| format!("{root}{n}/")).filter(|d| !excluded.is_dir(d)).collect();
    let mut visited = 1usize;
    let mut depth = 1usize;
    while !level.is_empty() {
        let budget = limits.max_dirs.saturating_sub(visited);
        if depth > limits.max_depth || budget == 0 {
            tree.truncated = true;
            break;
        }
        if level.len() > budget {
            level.truncate(budget);
            tree.truncated = true;
        }
        visited += level.len();
        let mut next = Vec::new();
        read_level(&level, folder_index, limits.threads, &mut buf, &mut tree.entries, &mut next);
        if !excluded.is_empty() {
            next.retain(|d| !excluded.is_dir(d));
        }
        level = next;
        depth += 1;
    }
    Ok(tree)
}

/// [`scan_tree_excluding`]이 이 폴더에서 한도에 걸릴지만 알아본다. 같은 순서와 규칙으로 디렉터리를 세지만
/// 파일 항목을 만들지 않고 스레드도 나누지 않는다. 앱을 켤 때 색인이 필요한 폴더인지 판단하는 데 쓴다.
/// 그 판단에 파일 수만 개의 항목을 잠깐 만들었다 버리면, 놓은 메모리가 조각으로 남아 대기 메모리가 된다.
pub fn exceeds_limits(folder: &Path, limits: TreeLimits, exclude: &[String]) -> Result<bool, ScanError> {
    let root = base_prefix(folder).ok_or(ScanError::Failed(-1))?;
    let excluded = filter::Excluded::new(&root, exclude);
    let (mut buf, mut files, mut names) = (Vec::new(), Vec::new(), Vec::new());
    // 시각 기준을 끝까지 올리면 캐시 표시 파일 말고는 항목을 만들지 않는다.
    read_dir_batched(&root, 0, &mut buf, &mut files, Some(&mut names), Nanos::MAX, &mut |batch| batch.clear())?;
    let mut level: Vec<String> =
        names.drain(..).map(|n| format!("{root}{n}/")).filter(|d| !excluded.is_dir(d)).collect();
    let mut visited = 1usize;
    let mut depth = 1usize;
    while !level.is_empty() {
        let budget = limits.max_dirs.saturating_sub(visited);
        if depth > limits.max_depth || budget == 0 || level.len() > budget {
            return Ok(true);
        }
        visited += level.len();
        let mut next = Vec::new();
        for dir in &level {
            names.clear();
            let mut tagged = false;
            let read = read_dir_batched(dir, 0, &mut buf, &mut files, Some(&mut names), Nanos::MAX, &mut |batch| {
                tagged = tagged || batch.iter().any(|e| e.name == filter::CACHE_TAG);
                batch.clear();
            });
            if read.is_ok() && !tagged {
                next.extend(names.drain(..).map(|n| format!("{dir}{n}/")).filter(|d| !excluded.is_dir(d)));
            }
        }
        level = next;
        depth += 1;
    }
    Ok(false)
}

/// 읽은 파일 묶음을 받아 가는 쪽.
pub(crate) type Batch<'a> = &'a mut dyn FnMut(&mut Vec<Entry>);

fn read_dir_batched(
    base: &str,
    folder_index: usize,
    buf: &mut Vec<u8>,
    out: &mut Vec<Entry>,
    dirs: Option<&mut Vec<String>>,
    newer_than: Nanos,
    batch: Batch,
) -> Result<(), ScanError> {
    #[cfg(target_os = "macos")]
    {
        macos::read_dir_batched(base, folder_index, buf, out, dirs, newer_than, Some(batch))
    }
    #[cfg(not(target_os = "macos"))]
    {
        portable::read_dir_batched(base, folder_index, buf, out, dirs, newer_than, Some(batch))
    }
}

/// [`walk`]가 넘기는 것.
pub enum Walked<'a> {
    /// 방금 읽은 파일 묶음. 받는 쪽이 꺼내 간다.
    Files(&'a mut Vec<Entry>),
    /// 이 폴더(`/`로 끝남)는 읽다 보니 캐시 폴더였다. 여기서 이미 넘긴 파일은 버려야 한다.
    Discard(&'a str),
}

/// 폴더와 그 하위 폴더를 한도 없이 끝까지 걷는다. 파일을 묶음(약 천 개)마다 `visit`에 넘기고 결과를 모아 두지
/// 않으므로, 파일이 수십만 개여도 메모리를 조금만 쓴다. 들어가지 않는 폴더는 [`scan_tree`]와 같다.
///
/// `visit`이 None을 돌려주면 그 디렉터리까지만 읽고 멈춘다. `Some(t)`를 돌려주면 계속하되, 다음 디렉터리부터
/// 최근 활동이 `t`보다 이른 파일은 넘기지 않는다. 받는 쪽이 어차피 버릴 파일의 항목을 만들지 않기 위해서다.
/// 전부 받으려면 `Some(Nanos::MIN)`을 돌려준다.
pub fn walk(
    folder: &Path,
    folder_index: usize,
    visit: &mut dyn FnMut(Walked) -> Option<Nanos>,
) -> Result<(), ScanError> {
    walk_excluding(folder, folder_index, &[], visit)
}

/// [`walk`]와 같지만 사용자가 제외한 하위 폴더(`folder` 기준 상대 경로)에는 들어가지 않는다.
pub fn walk_excluding(
    folder: &Path,
    folder_index: usize,
    exclude: &[String],
    visit: &mut dyn FnMut(Walked) -> Option<Nanos>,
) -> Result<(), ScanError> {
    let root = base_prefix(folder).ok_or(ScanError::Failed(-1))?;
    let excluded = filter::Excluded::new(&root, exclude);
    let (mut buf, mut files, mut names) = (Vec::new(), Vec::new(), Vec::new());
    let mut next = Some(Nanos::MIN);
    read_dir_batched(&root, folder_index, &mut buf, &mut files, Some(&mut names), Nanos::MIN, &mut |batch| {
        next = next.and_then(|_| visit(Walked::Files(batch)));
        batch.clear();
    })?;
    let mut stack: Vec<String> =
        names.drain(..).map(|n| format!("{root}{n}/")).filter(|d| !excluded.is_dir(d)).collect();
    while let Some(newer_than) = next {
        let Some(dir) = stack.pop() else { break };
        names.clear();
        let mut tagged = false;
        let read =
            read_dir_batched(&dir, folder_index, &mut buf, &mut files, Some(&mut names), newer_than, &mut |batch| {
                tagged = tagged || batch.iter().any(|e| e.name == filter::CACHE_TAG);
                next = next.and_then(|_| visit(Walked::Files(batch)));
                batch.clear();
            });
        if tagged {
            next = next.and_then(|_| visit(Walked::Discard(&dir)));
        } else if read.is_ok() {
            stack.extend(names.drain(..).map(|n| format!("{dir}{n}/")).filter(|d| !excluded.is_dir(d)));
        }
    }
    Ok(())
}

/// 한 층의 디렉터리를 읽어 파일은 `files`에, 다음 층의 디렉터리 경로는 `next`에 더한다. 순서는 `level`의 순서를 따른다.
fn read_level(
    level: &[String],
    folder_index: usize,
    threads: usize,
    buf: &mut Vec<u8>,
    files: &mut Vec<Entry>,
    next: &mut Vec<String>,
) {
    let threads = threads.min(level.len() / PARALLEL_MIN_DIRS).max(1);
    if threads == 1 {
        read_chunk(level, folder_index, buf, files, next);
        return;
    }
    let size = level.len().div_ceil(threads);
    let parts: Vec<(Vec<Entry>, Vec<String>)> = std::thread::scope(|scope| {
        let handles: Vec<_> = level
            .chunks(size)
            .map(|chunk| {
                scope.spawn(move || {
                    let (mut f, mut d) = (Vec::new(), Vec::new());
                    read_chunk(chunk, folder_index, &mut Vec::new(), &mut f, &mut d);
                    (f, d)
                })
            })
            .collect();
        handles.into_iter().map(|h| h.join().unwrap_or_default()).collect()
    });
    for (mut f, mut d) in parts {
        files.append(&mut f);
        next.append(&mut d);
    }
}

/// 스레드 하나가 맡는 디렉터리가 이보다 적으면 나누지 않는다. 스레드를 만드는 비용이 더 크다.
const PARALLEL_MIN_DIRS: usize = 32;

fn read_chunk(dirs: &[String], folder_index: usize, buf: &mut Vec<u8>, files: &mut Vec<Entry>, next: &mut Vec<String>) {
    let mut names = Vec::new();
    for dir in dirs {
        let start = files.len();
        names.clear();
        let read = read_dir(dir, folder_index, buf, files, Some(&mut names));
        if read.is_err() || files[start..].iter().any(|e| e.name == filter::CACHE_TAG) {
            files.truncate(start);
            continue;
        }
        names.sort_unstable();
        next.extend(names.drain(..).map(|n| format!("{dir}{n}/")));
    }
}

/// 모든 폴더의 결과를 합쳐 정렬한다. 폴더별 실패는 그 폴더에만 남긴다.
#[derive(Debug, Default)]
pub struct Collected {
    pub entries: Vec<Entry>,
    pub failures: Vec<(usize, ScanError)>,
    /// 한도에 걸려 일부만 읽은 폴더.
    pub truncated: Vec<usize>,
}

/// 등록한 폴더 바로 아래만 읽는다.
pub fn collect(folders: &[PathBuf], key: SortKey, now: Nanos) -> Collected {
    let folders: Vec<Folder> = folders.iter().map(Folder::flat).collect();
    collect_folders(&folders, key, now, TreeLimits::default())
}

pub fn collect_folders(folders: &[Folder], key: SortKey, now: Nanos, limits: TreeLimits) -> Collected {
    collect_folders_with(folders, key, now, limits, &mut |_, _| None)
}

/// [`collect_folders`]와 같지만, 하위 폴더를 포함하는 폴더마다 먼저 `indexed`에 묻는다. 파일 목록을 돌려주면
/// 그 폴더는 읽지 않고 그 목록을 쓴다. 큰 폴더의 색인([`crate::index`])을 끼워 넣는 자리다.
pub fn collect_folders_with(
    folders: &[Folder],
    key: SortKey,
    now: Nanos,
    limits: TreeLimits,
    indexed: &mut dyn FnMut(usize, &Folder) -> Option<Vec<Entry>>,
) -> Collected {
    let mut out = Collected::default();
    // 하위 폴더를 포함하는 폴더 안에 다른 등록 폴더가 있으면 같은 파일이 두 번 나온다.
    // 그때만 더 깊은 폴더부터 읽어, 이미 나온 경로를 바깥 폴더의 결과에서 뺀다.
    let bases: Vec<Option<String>> = folders.iter().map(|f| base_prefix(&f.path)).collect();
    let nested = folders.iter().enumerate().any(|(i, f)| {
        f.recursive
            && bases.iter().enumerate().any(|(j, b)| {
                i != j && matches!((&bases[i], b), (Some(outer), Some(inner)) if inner.starts_with(outer.as_str()))
            })
    });
    let mut order_of: Vec<usize> = (0..folders.len()).collect();
    if nested {
        order_of.sort_by_key(|&i| std::cmp::Reverse(bases[i].as_ref().map_or(0, String::len)));
    }
    let mut seen: HashSet<String> = HashSet::new();
    for i in order_of {
        let f = &folders[i];
        let result = if let Some(entries) = f.recursive.then(|| indexed(i, f)).flatten() {
            Ok(Tree { entries, truncated: false })
        } else if f.recursive {
            scan_tree_excluding(&f.path, i, limits, &f.exclude)
        } else {
            scan(&f.path, i).map(|entries| Tree { entries, truncated: false })
        };
        match result {
            Ok(mut tree) => {
                if tree.truncated {
                    out.truncated.push(i);
                }
                if nested {
                    tree.entries.retain(|e| seen.insert(e.path.clone()));
                }
                out.entries.append(&mut tree.entries);
            }
            Err(err) => out.failures.push((i, err)),
        }
    }
    out.failures.sort_by_key(|(i, _)| *i);
    out.truncated.sort_unstable();
    order::sort(&mut out.entries, key, now);
    out
}

/// 현재 시각(나노초).
pub fn now() -> Nanos {
    std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map(|d| d.as_nanos() as Nanos).unwrap_or(0)
}
