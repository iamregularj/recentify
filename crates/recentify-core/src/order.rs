//! 정렬 규칙.

use crate::entry::{Entry, Nanos};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum SortKey {
    /// 추가된 날짜와 수정 시각 중 늦은 쪽. 기본값.
    #[default]
    Activity,
    /// macOS의 ‘추가된 날짜’.
    Added,
    /// 파일 내용의 마지막 수정 시각.
    Modified,
}

impl SortKey {
    /// ⌘T의 순환 순서: 최근 활동 → 추가된 날짜 → 수정 시각.
    pub fn next(self) -> SortKey {
        match self {
            SortKey::Activity => SortKey::Added,
            SortKey::Added => SortKey::Modified,
            SortKey::Modified => SortKey::Activity,
        }
    }

    pub fn time(self, e: &Entry) -> Option<Nanos> {
        match self {
            SortKey::Activity => e.activity().map(|(t, _)| t),
            SortKey::Added => e.added,
            SortKey::Modified => e.modified,
        }
    }
}

/// 정렬에 쓰는 시각. 미래 시각은 호출 시각으로 낮추고, 시각이 없으면 가장 작은 값으로 둔다.
pub fn sort_time(key: SortKey, e: &Entry, now: Nanos) -> Nanos {
    key.time(e).map_or(Nanos::MIN, |t| t.min(now))
}

/// 정렬 시각 내림차순, 시각 없는 파일은 끝, 동률은 절대 경로의 UTF-8 바이트 오름차순.
pub fn sort(entries: &mut Vec<Entry>, key: SortKey, now: Nanos) {
    // 항목을 직접 옮기며 비교하지 않고, 시각을 한 번씩만 계산해 위치 배열을 정렬한 뒤 재배치한다.
    let times: Vec<Nanos> = entries.iter().map(|e| sort_time(key, e, now)).collect();
    let mut idx: Vec<usize> = (0..entries.len()).collect();
    idx.sort_unstable_by(|&a, &b| {
        times[b].cmp(&times[a]).then_with(|| entries[a].path.as_bytes().cmp(entries[b].path.as_bytes()))
    });
    let mut slots: Vec<Option<Entry>> = std::mem::take(entries).into_iter().map(Some).collect();
    entries.extend(idx.into_iter().map(|i| slots[i].take().expect("each index once")));
}
