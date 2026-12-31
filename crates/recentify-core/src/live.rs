//! 큰 폴더 하나의 최근 파일 색인을 살려 둔다(macOS). 변경 알림을 먼저 받기 시작하고, 백그라운드에서
//! 폴더를 한 번 끝까지 걸어 색인을 채운다. 그 뒤로는 알림이 온 경로만 확인한다.

use crate::entry::Entry;
use crate::index::{Change, RecentIndex};
use crate::scan::{self, Probe, Walked};
use crate::watch::{self, Watcher};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::{Arc, Mutex, MutexGuard};
use std::time::{Duration, Instant};

/// 변경 알림을 묶는 간격(초). 조용하던 폴더의 첫 변경은 기다리지 않고 온다.
const LATENCY: f64 = 1.0;

/// 색인을 다시 채우는 최소 간격. 빌드처럼 파일을 만들고 지우기를 되풀이하는 작업이 폴더를 계속 걷게 하지 않는다.
const REFILL_GAP: Duration = Duration::from_secs(60);

struct Shared {
    folder: PathBuf,
    /// 사용자가 제외한 하위 폴더(등록한 폴더 기준 상대 경로).
    exclude: Vec<String>,
    /// 파일 시스템이 쓰는 실제 경로(`/`로 끝남). 등록한 표기와 다르면 알림의 경로를 바꿔 준다.
    real_base: String,
    index: Mutex<RecentIndex>,
    ready: AtomicBool,
    /// 색인을 다시 채울 때마다 올린다. 이전 작업은 자기 번호가 지났으면 멈춘다.
    generation: AtomicU64,
    events: AtomicU64,
    capacity: usize,
    /// 다시 채우는 동안 들어온 변경. 새 색인으로 바꾼 직후 한 번 더 반영한다. 다시 채우는 중이 아니면 None.
    /// 잠글 때는 `index`를 먼저 잠근다.
    pending: Mutex<Option<Vec<(String, Change)>>>,
    last_refill: Mutex<Option<Instant>>,
}

impl Shared {
    fn index(&self) -> MutexGuard<'_, RecentIndex> {
        self.index.lock().unwrap_or_else(|poisoned| poisoned.into_inner())
    }

    fn pending(&self) -> MutexGuard<'_, Option<Vec<(String, Change)>>> {
        self.pending.lock().unwrap_or_else(|poisoned| poisoned.into_inner())
    }
}

pub struct Live {
    shared: Arc<Shared>,
    watcher: Watcher,
}

impl Live {
    pub fn start(folder: &Path, capacity: usize) -> Option<Live> {
        Live::start_excluding(folder, capacity, &[])
    }

    /// [`Live::start`]와 같지만 사용자가 제외한 하위 폴더(등록한 폴더 기준 상대 경로)는 색인에 넣지 않는다.
    pub fn start_excluding(folder: &Path, capacity: usize, exclude: &[String]) -> Option<Live> {
        let index = RecentIndex::new(folder, capacity)?.excluding(exclude);
        let real = std::fs::canonicalize(folder).ok()?;
        let shared = Arc::new(Shared {
            folder: folder.to_path_buf(),
            exclude: exclude.to_vec(),
            real_base: scan::base_prefix(&real)?,
            index: Mutex::new(index),
            ready: AtomicBool::new(false),
            generation: AtomicU64::new(0),
            events: AtomicU64::new(0),
            capacity,
            pending: Mutex::new(None),
            last_refill: Mutex::new(None),
        });
        let for_events = shared.clone();
        let watcher = Watcher::start(&real, LATENCY, move |events| on_events(&for_events, events))?;
        fill(&shared);
        Some(Live { shared, watcher })
    }

    /// 폴더를 끝까지 한 번 읽었는지. 그 전에는 색인이 비었거나 덜 찼다.
    pub fn is_ready(&self) -> bool {
        self.shared.ready.load(Ordering::Acquire)
    }

    /// 지금까지 받은 알림 수(측정용).
    pub fn events(&self) -> u64 {
        self.shared.events.load(Ordering::Relaxed)
    }

    /// 방금 일어난 변경까지 반영한 최근 파일. 색인이 준비되지 않았거나 폴더가 없어졌으면 None.
    pub fn snapshot(&self, folder_index: usize) -> Option<Snapshot> {
        if !self.is_ready() || !matches!(scan::probe(&self.shared.real_base, 0), Probe::Dir { .. }) {
            return None;
        }
        self.watcher.flush();
        if !self.is_ready() {
            return None; // 밀린 알림을 받다가 다시 채우기로 했다
        }
        let index = self.shared.index();
        let snapshot = Snapshot { entries: index.snapshot(folder_index), capped: index.is_capped() };
        let stale = index.needs_refill();
        drop(index);
        if stale {
            refill_keeping(&self.shared); // 간격 제한에 걸려 미뤄진 다시 채우기를 여기서도 시도한다
        }
        Some(snapshot)
    }
}

impl Drop for Live {
    fn drop(&mut self) {
        self.shared.generation.fetch_add(1, Ordering::AcqRel); // 채우는 중이면 멈춘다
    }
}

pub struct Snapshot {
    pub entries: Vec<Entry>,
    /// 색인이 가득 차서 오래된 파일은 빠져 있다.
    pub capped: bool,
}

fn on_events(shared: &Arc<Shared>, events: &[watch::Event]) {
    shared.events.fetch_add(events.len() as u64, Ordering::Relaxed);
    let registered = shared.index().base().to_string();
    let mut changes: Vec<(String, Change)> = Vec::with_capacity(events.len());
    let mut refill = false;
    for &(path, flags) in events {
        if flags & (watch::MUST_RESCAN | watch::ROOT_CHANGED) != 0 {
            refill = true;
            continue;
        }
        let Some(rel) = path.strip_prefix(shared.real_base.as_str()) else { continue };
        let change = if flags & watch::ITEM_IS_DIR == 0 {
            Change::File
        } else if flags & watch::ITEM_RENAMED != 0 {
            Change::DirMoved
        } else {
            Change::Dir
        };
        changes.push((format!("{registered}{rel}"), change));
    }
    if refill {
        fill(shared);
        return;
    }
    changes.sort_unstable_by(|a, b| a.0.cmp(&b.0));
    changes.dedup_by(|a, b| a.0 == b.0 && a.1 == b.1);
    let mut index = shared.index();
    let mut pending = shared.pending();
    for (path, change) in changes {
        index.apply(&path, change);
        if let Some(recorded) = pending.as_mut() {
            recorded.push((path, change));
        }
    }
    let stale = index.needs_refill();
    drop(pending);
    drop(index);
    if stale {
        refill_keeping(shared);
    }
}

/// 지금 색인은 그대로 쓰게 두고, 백그라운드에서 폴더를 끝까지 걸어 만든 새 색인으로 바꾼다.
/// 색인이 버렸던 파일을 다시 들여야 할 때 쓴다([`RecentIndex::needs_refill`]). 걷는 동안 들어온 변경은
/// 적어 두었다가 새 색인에 한 번 더 반영한다. 걷는 쪽이 그 변경보다 먼저 읽었을 수 있기 때문이다.
fn refill_keeping(shared: &Arc<Shared>) {
    if !shared.ready.load(Ordering::Acquire) {
        return; // 처음 채우는 중이다. 그쪽이 끝까지 읽는다
    }
    {
        let mut pending = shared.pending();
        let mut last = shared.last_refill.lock().unwrap_or_else(|poisoned| poisoned.into_inner());
        if pending.is_some() || last.is_some_and(|t| t.elapsed() < REFILL_GAP) {
            return;
        }
        *last = Some(Instant::now());
        *pending = Some(Vec::new());
    }
    let mine = shared.generation.load(Ordering::Acquire);
    let worker = shared.clone();
    let spawned = std::thread::Builder::new().name("recentify-index".into()).spawn(move || {
        let shared = worker;
        lower_priority();
        let current = || shared.generation.load(Ordering::Acquire) == mine;
        let fresh = RecentIndex::new(&shared.folder, shared.capacity).map(|i| i.excluding(&shared.exclude));
        let fresh = fresh.and_then(|mut fresh| {
            let walked = scan::walk_excluding(&shared.folder, 0, &shared.exclude, &mut |step| {
                if !current() {
                    return None;
                }
                match step {
                    Walked::Files(files) => files.drain(..).for_each(|e| fresh.offer(e)),
                    Walked::Discard(dir) => fresh.remove_under(dir),
                }
                Some(fresh.floor())
            });
            walked.is_ok().then_some(fresh)
        });
        let mut index = shared.index();
        // 그사이 통째로 다시 채우기([`fill`])가 시작됐으면 물러난다. 적어 둔 변경도 그쪽이 치웠다.
        if current() {
            let mut recorded = shared.pending().take().unwrap_or_default();
            if let Some(mut fresh) = fresh {
                fresh.trim();
                recorded.sort_unstable_by(|a, b| a.0.cmp(&b.0));
                recorded.dedup_by(|a, b| a.0 == b.0 && a.1 == b.1);
                for (path, change) in recorded {
                    fresh.apply(&path, change);
                }
                *index = fresh;
            }
        }
        drop(index);
        release_freed_memory();
    });
    if spawned.is_err() {
        *shared.pending() = None;
    }
}

/// 색인을 비우고 백그라운드에서 폴더를 끝까지 걸어 다시 채운다. 걷는 동안에도 알림은 색인에 반영된다.
fn fill(shared: &Arc<Shared>) {
    let mine = shared.generation.fetch_add(1, Ordering::AcqRel) + 1;
    shared.ready.store(false, Ordering::Release);
    shared.index().clear();
    *shared.pending() = None; // 다시 채우던 중이었다면 그 작업은 번호가 지나 물러난다
    let shared = shared.clone();
    let spawned = std::thread::Builder::new().name("recentify-index".into()).spawn(move || {
        lower_priority();
        let current = || shared.generation.load(Ordering::Acquire) == mine;
        let walked = scan::walk_excluding(&shared.folder, 0, &shared.exclude, &mut |step| {
            if !current() {
                return None;
            }
            let mut index = shared.index();
            match step {
                Walked::Files(files) => files.drain(..).for_each(|e| index.offer(e)),
                Walked::Discard(dir) => index.remove_under(dir),
            }
            Some(index.floor())
        });
        if walked.is_ok() && current() {
            shared.index().trim();
            shared.ready.store(true, Ordering::Release);
        }
        release_freed_memory();
    });
    drop(spawned); // 스레드를 못 만들면 준비되지 않은 채로 남고, 호출하는 쪽은 한도 안의 열거를 쓴다
}

/// 폴더를 걷는 동안 잠깐 쓰고 놓은 메모리를 시스템에 돌려준다. 돌려주지 않으면 대기 메모리로 남는다.
fn release_freed_memory() {
    extern "C" {
        fn malloc_zone_pressure_relief(zone: *mut std::ffi::c_void, goal: usize) -> usize;
    }
    unsafe { malloc_zone_pressure_relief(std::ptr::null_mut(), 0) };
}

/// 색인을 채우는 스레드는 급하지 않다. 사용자가 하는 일을 방해하지 않도록 우선순위를 낮춘다.
fn lower_priority() {
    extern "C" {
        fn pthread_set_qos_class_self_np(qos: u32, relative: i32) -> i32;
    }
    const QOS_CLASS_UTILITY: u32 = 0x11;
    unsafe { pthread_set_qos_class_self_np(QOS_CLASS_UTILITY, 0) };
}
