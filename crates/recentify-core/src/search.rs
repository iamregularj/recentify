//! 검색 일치 규칙.
//! NFKD로 분해하고 소문자로 접은 UTF-8 바이트에서 부분 문자열을 찾는다.
//! 한글은 자모 단위로 비교되므로 조합 중인 ‘하’나 호환 자모 ‘ㅎ’도 ‘한글’과 일치한다.

use memchr::memmem;
use unicode_normalization::UnicodeNormalization;

pub fn fold(text: &str) -> String {
    text.nfkd().flat_map(char::to_lowercase).nfkd().collect()
}

/// 한 번 호출하는 동안 파일명 검색 키를 만들어 두고 검색어마다 재사용한다.
pub struct SearchIndex {
    keys: Vec<Box<[u8]>>,
}

impl SearchIndex {
    pub fn new<'a>(names: impl IntoIterator<Item = &'a str>) -> Self {
        SearchIndex { keys: names.into_iter().map(|n| fold(n).into_bytes().into_boxed_slice()).collect() }
    }

    pub fn len(&self) -> usize {
        self.keys.len()
    }

    pub fn is_empty(&self) -> bool {
        self.keys.is_empty()
    }

    /// 일치하는 항목의 위치를 원래 순서(정렬 순서) 그대로 돌려준다.
    pub fn matches(&self, query: &str) -> Vec<usize> {
        let needle = fold(query);
        if needle.is_empty() {
            return (0..self.keys.len()).collect();
        }
        let finder = memmem::Finder::new(needle.as_bytes());
        self.keys.iter().enumerate().filter(|(_, k)| finder.find(k).is_some()).map(|(i, _)| i).collect()
    }
}

/// 검색어가 이름에서 일치한 구간을 글자 단위(시작, 길이)로 돌려준다. 화면의 강조 표시에만 쓴다.
/// 글자마다 접은 길이를 구해, 접은 바이트 위치를 원래 글자 위치로 되돌린다.
/// 한글은 자모 단위로 일치하므로 ‘하’로 찾으면 ‘한’ 한 글자가 구간이 된다.
pub fn hit(name: &str, query: &str) -> Option<(usize, usize)> {
    let needle = fold(query);
    if needle.is_empty() {
        return None;
    }
    let mut folded = String::new();
    let mut ends = Vec::new();
    for c in name.chars() {
        folded.push_str(&fold(c.encode_utf8(&mut [0u8; 4])));
        ends.push(folded.len());
    }
    let start = memmem::find(folded.as_bytes(), needle.as_bytes())?;
    let end = start + needle.len();
    let first = ends.iter().position(|&e| e > start)?;
    let last = ends.iter().position(|&e| e >= end)?;
    Some((first, last - first + 1))
}
