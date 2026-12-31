//! 큰 폴더의 최근 파일 색인.
//!
//! 하위 폴더가 한도보다 많은 폴더는 호출할 때마다 끝까지 읽을 수 없다. 그런 폴더는 한 번만 끝까지 걷고,
//! 그 뒤로는 파일 시스템이 알려 주는 변경 경로만 확인해 ‘최근 활동이 늦은 파일 N개’를 유지한다.
//! 파일 본문은 읽지 않는다. 이 모듈은 플랫폼에 의존하지 않고, 변경 알림을 받는 쪽은 [`crate::live`]가 맡는다.

use crate::entry::{Entry, Nanos};
use crate::filter;
use crate::scan::{self, Probe, TreeLimits};
use std::collections::HashMap;
use std::path::Path;

/// 색인 하나가 기억하는 파일 수의 기본값.
pub const DEFAULT_CAPACITY: usize = 5_000;

/// 들어가도 되는 폴더인지 기억해 두는 개수. 넘으면 비우고 다시 채운다.
const DIR_CACHE_LIMIT: usize = 4_096;

/// 옮겨 온 폴더 하나를 읽을 때의 한도.
const MOVED_DIR_LIMITS: TreeLimits = TreeLimits { max_depth: 8, max_dirs: 2_000, threads: 1 };

/// 파일 시스템이 알려 준 변경의 종류.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Change {
    /// 파일이 생기거나, 바뀌거나, 없어졌다.
    File,
    /// 폴더가 생기거나 없어졌다.
    Dir,
    /// 폴더가 옮겨지거나 이름이 바뀌었다. 안에 든 파일은 따로 알림이 오지 않는다.
    DirMoved,
}

/// 색인이 파일 하나에 대해 기억하는 것. 경로는 표의 열쇠로 한 번만 두고, 이름은 그 안의 위치로 기억한다.
#[derive(Debug, Clone, Copy)]
struct Meta {
    added: Option<Nanos>,
    modified: Option<Nanos>,
    file_id: Option<u64>,
    name_at: u32,
}

impl Meta {
    /// 최근 활동 시각([`Entry::activity`]와 같은 규칙). 시각이 없으면 가장 작은 값.
    fn time(&self) -> Nanos {
        match (self.added, self.modified) {
            (Some(a), Some(m)) => a.max(m),
            (Some(t), None) | (None, Some(t)) => t,
            (None, None) => Nanos::MIN,
        }
    }
}

#[derive(Debug)]
pub struct RecentIndex {
    /// 등록한 표기의 폴더 경로. `/`로 끝난다.
    base: String,
    capacity: usize,
    entries: HashMap<String, Meta>,
    /// 한 번이라도 줄였다면 그때 잘라 낸 시각. 이보다 이른 파일은 색인이 찼을 때 받지 않는다.
    floor: Option<Nanos>,
    /// 폴더 경로(`/`로 끝남) → 그 안의 파일을 목록에 올려도 되는지.
    dir_ok: HashMap<String, bool>,
    /// 사용자가 제외한 하위 폴더. 그 아래에서 온 변경은 확인하지 않는다.
    excluded: filter::Excluded,
    /// 옮겨 온 폴더를 한도 때문에 끝까지 읽지 못했다. 다시 채워야 빠진 파일이 들어온다.
    incomplete: bool,
}

impl RecentIndex {
    pub fn new(folder: &Path, capacity: usize) -> Option<RecentIndex> {
        Some(RecentIndex {
            base: scan::base_prefix(folder)?,
            capacity: capacity.max(1),
            // 찼다가 줄이는 크기까지 미리 잡아, 표가 자라며 옮겨 다니지 않게 한다.
            entries: HashMap::with_capacity(capacity.max(1) + capacity / 4 + 1),
            floor: None,
            dir_ok: HashMap::new(),
            excluded: filter::Excluded::default(),
            incomplete: false,
        })
    }

    /// 사용자가 제외한 하위 폴더(등록한 폴더 기준 상대 경로)를 정한다.
    pub fn excluding(mut self, relative: &[String]) -> RecentIndex {
        self.excluded = filter::Excluded::new(&self.base, relative);
        self
    }

    pub fn base(&self) -> &str {
        &self.base
    }

    pub fn len(&self) -> usize {
        self.entries.len()
    }

    pub fn is_empty(&self) -> bool {
        self.entries.is_empty()
    }

    /// 색인이 가득 차서 오래된 파일을 버린 적이 있다.
    pub fn is_capped(&self) -> bool {
        self.floor.is_some()
    }

    /// 색인이 찼을 때, 이 시각보다 이른 파일은 넣어도 받지 않는다. 아직 덜 찼으면 가장 작은 값.
    pub fn floor(&self) -> Nanos {
        match self.floor {
            Some(f) if self.entries.len() >= self.capacity => f,
            _ => Nanos::MIN,
        }
    }

    pub fn clear(&mut self) {
        self.entries.clear();
        self.dir_ok.clear();
        self.floor = None;
        self.incomplete = false;
    }

    pub fn capacity(&self) -> usize {
        self.capacity
    }

    /// 폴더를 다시 끝까지 읽어야 하는지. 색인은 최근 것만 남기고 버리므로, 남긴 파일이 많이 지워지면
    /// 버렸던 파일이 그 자리에 와야 하는데 색인은 그 파일을 모른다. 절반 아래로 줄면 다시 읽는다.
    /// 옮겨 온 폴더를 다 읽지 못했을 때도 그렇다.
    pub fn needs_refill(&self) -> bool {
        self.incomplete || (self.floor.is_some() && self.entries.len() < self.capacity / 2)
    }

    /// 파일 하나를 넣거나 갱신한다. 색인이 찼고 이 파일이 잘라 낸 시각보다 이르면 받지 않는다.
    pub fn offer(&mut self, e: Entry) {
        let Ok(name_at) = u32::try_from(e.path.len() - e.name.len().min(e.path.len())) else { return };
        let meta = Meta { added: e.added, modified: e.modified, file_id: e.file_id, name_at };
        if self.entries.len() >= self.capacity && self.floor.is_some_and(|f| meta.time() < f) {
            self.entries.remove(&e.path);
            return;
        }
        self.entries.insert(e.path, meta);
        if self.entries.len() > self.capacity + self.capacity / 4 {
            self.trim();
        }
    }

    /// 최근 활동이 늦은 `capacity`개만 남긴다. 같은 시각이 겹치면 조금 더 남을 수 있다.
    pub fn trim(&mut self) {
        if self.entries.len() <= self.capacity {
            return;
        }
        let mut times: Vec<Nanos> = self.entries.values().map(Meta::time).collect();
        let cut_at = times.len() - self.capacity;
        let (_, cut, _) = times.select_nth_unstable(cut_at);
        let cut = *cut;
        self.entries.retain(|_, m| m.time() >= cut);
        self.floor = Some(cut);
    }

    pub fn remove(&mut self, path: &str) {
        self.entries.remove(path);
    }

    /// `dir`(`/`로 끝남) 아래의 파일을 모두 뺀다.
    pub fn remove_under(&mut self, dir: &str) {
        self.entries.retain(|p, _| !p.starts_with(dir));
    }

    /// 변경된 경로 하나를 확인해 색인에 반영한다. 경로는 등록한 표기를 쓴다.
    pub fn apply(&mut self, path: &str, change: Change) {
        let Some(rel) = path.strip_prefix(self.base.as_str()) else { return };
        if rel.is_empty() || self.excluded.covers(path) {
            return;
        }
        let cut = rel.rfind('/').map_or(0, |i| i + 1);
        // 이름만으로 제외되는 폴더 아래라면 파일을 확인할 필요도 없다.
        if rel[..cut].split('/').any(|d| !d.is_empty() && !filter::should_descend(d, false)) {
            return;
        }
        let parent = &path[..self.base.len() + cut];
        match scan::probe(path, 0) {
            Probe::Gone => {
                self.entries.remove(path);
                if change != Change::File {
                    self.remove_under(&format!("{path}/"));
                    self.dir_ok.clear();
                }
            }
            Probe::Skip => {
                self.entries.remove(path);
            }
            Probe::Dir { .. } => {
                if change == Change::DirMoved {
                    self.dir_ok.clear();
                    self.adopt(path);
                }
            }
            Probe::File(e) => {
                if e.name == filter::CACHE_TAG && cut > 0 {
                    // 캐시 표시가 생겼다. 이 폴더는 이제 통째로 제외한다.
                    self.dir_ok.clear();
                    self.remove_under(parent);
                } else if self.descendable(parent) {
                    self.offer(e);
                } else {
                    self.entries.remove(path);
                }
            }
        }
    }

    /// 옮겨 온 폴더의 파일을 읽어 넣는다.
    fn adopt(&mut self, dir: &str) {
        let name = dir.rsplit('/').next().unwrap_or("");
        let prefix = format!("{dir}/");
        self.remove_under(&prefix);
        if !filter::should_descend(name, false) || !self.descendable(&prefix) {
            return;
        }
        if let Ok(tree) = scan::scan_tree(Path::new(dir), 0, MOVED_DIR_LIMITS) {
            // 한도보다 깊거나 큰 폴더는 여기서 다 읽지 않는다. 알림을 받는 중에 오래 붙잡지 않고, 다시 채울 때 마저 읽는다.
            self.incomplete = self.incomplete || tree.truncated;
            for e in tree.entries {
                // 옮겨 온 폴더 안에 제외한 폴더가 들어 있을 수 있다.
                if !self.excluded.covers(&e.path) {
                    self.offer(e);
                }
            }
        }
    }

    /// 이 폴더(`/`로 끝남)의 파일을 목록에 올려도 되는지. 등록한 폴더와의 사이에 숨김 폴더나
    /// 캐시 표시가 있는 폴더, 심볼릭 링크가 있으면 올리지 않는다. 이름 규칙은 호출하는 쪽에서 이미 봤다.
    fn descendable(&mut self, dir: &str) -> bool {
        if dir.len() <= self.base.len() {
            return true;
        }
        if let Some(&known) = self.dir_ok.get(dir) {
            return known;
        }
        let bare = &dir[..dir.len() - 1];
        let up = bare.rfind('/').map_or(0, |i| i + 1);
        let ok = self.descendable(&dir[..up])
            && matches!(scan::probe(bare, 0), Probe::Dir { hidden: false })
            && !matches!(scan::probe(&format!("{dir}{}", filter::CACHE_TAG), 0), Probe::File(_));
        if self.dir_ok.len() >= DIR_CACHE_LIMIT {
            self.dir_ok.clear();
        }
        self.dir_ok.insert(dir.to_string(), ok);
        ok
    }

    /// 지금 기억하는 파일을 등록 폴더 번호를 붙여 내준다. 순서는 정해져 있지 않다.
    pub fn snapshot(&self, folder_index: usize) -> Vec<Entry> {
        self.entries
            .iter()
            .map(|(path, m)| Entry {
                path: path.clone(),
                name: path[m.name_at as usize..].to_string(),
                folder: folder_index,
                added: m.added,
                modified: m.modified,
                file_id: m.file_id,
            })
            .collect()
    }
}
