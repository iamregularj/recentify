/// 유닉스 기준 시각부터의 나노초.
pub type Nanos = i64;

/// 목록의 한 행이 되는 파일. 파일 본문은 담지 않고 디렉터리 메타데이터만 담는다.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Entry {
    /// 등록한 폴더 경로에 파일명을 붙인 절대 경로.
    pub path: String,
    /// 파일명(경로의 마지막 구성 요소).
    pub name: String,
    /// 등록한 폴더 목록에서의 위치.
    pub folder: usize,
    /// macOS의 ‘추가된 날짜’. 파일 시스템이 주지 않으면 None.
    pub added: Option<Nanos>,
    /// 파일 내용의 마지막 수정 시각.
    pub modified: Option<Nanos>,
    /// 파일 식별자(inode 등). 목록과 함께 읽어 두기만 하고 비교에는 쓰지 않는다. 임시 파일에 쓴 뒤 이름을 바꿔
    /// 저장하는 편집기가 많아, 같은 파일을 고쳤을 뿐인데도 식별자가 바뀌기 때문이다.
    pub file_id: Option<u64>,
}

/// 최근 활동 기준에서 정렬 시각이 어느 값에서 왔는지.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum TimeSource {
    Added,
    Modified,
}

impl Entry {
    /// 최근 활동의 시각과 출처. 두 시각 중 늦은 쪽이며, 같으면 추가로 본다.
    pub fn activity(&self) -> Option<(Nanos, TimeSource)> {
        match (self.added, self.modified) {
            (Some(a), Some(m)) if m > a => Some((m, TimeSource::Modified)),
            (Some(a), _) => Some((a, TimeSource::Added)),
            (None, Some(m)) => Some((m, TimeSource::Modified)),
            (None, None) => None,
        }
    }
}
