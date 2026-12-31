//! 플랫폼 독립 규칙 테스트. 고정 시각과 경로를 쓴다.

use recentify_core::insertion::{contains_unsafe_character, insertion_text, quote_posix, InsertionError};
use recentify_core::labels::folder_labels;
use recentify_core::order::{sort, SortKey};
use recentify_core::search::SearchIndex;
use recentify_core::{filter, Entry, TimeSource};

const S: i64 = 1_000_000_000;

fn e(path: &str, added: Option<i64>, modified: Option<i64>) -> Entry {
    Entry {
        path: path.into(),
        name: path.rsplit('/').next().unwrap().into(),
        folder: 0,
        added: added.map(|t| t * S),
        modified: modified.map(|t| t * S),
        file_id: None,
    }
}

fn order(mut v: Vec<Entry>, key: SortKey, now: i64) -> Vec<String> {
    sort(&mut v, key, now * S);
    v.into_iter().map(|e| e.path).collect()
}

// ---- 정렬

/// 세 파일: z(t0), x(t1, 이후 t3에 수정), y(t2에 옮겨 넣음, 수정 시각은 오래전).
fn three_files() -> Vec<Entry> {
    vec![
        e("/z/old.txt", Some(100), Some(100)),
        e("/x/data.csv", Some(200), Some(400)),
        e("/y/data.csv", Some(300), Some(1)),
    ]
}

#[test]
fn sorts_by_activity() {
    assert_eq!(order(three_files(), SortKey::Activity, 1000), ["/x/data.csv", "/y/data.csv", "/z/old.txt"]);
}

#[test]
fn sorts_by_added() {
    assert_eq!(order(three_files(), SortKey::Added, 1000), ["/y/data.csv", "/x/data.csv", "/z/old.txt"]);
}

#[test]
fn sorts_by_modified() {
    assert_eq!(order(three_files(), SortKey::Modified, 1000), ["/x/data.csv", "/z/old.txt", "/y/data.csv"]);
}

#[test]
fn default_key_is_activity_and_cycles() {
    assert_eq!(SortKey::default(), SortKey::Activity);
    assert_eq!(SortKey::Activity.next(), SortKey::Added);
    assert_eq!(SortKey::Added.next(), SortKey::Modified);
    assert_eq!(SortKey::Modified.next(), SortKey::Activity);
}

#[test]
fn activity_source() {
    assert_eq!(e("/a", Some(5), Some(9)).activity(), Some((9 * S, TimeSource::Modified)));
    assert_eq!(e("/a", Some(9), Some(5)).activity(), Some((9 * S, TimeSource::Added)));
    assert_eq!(e("/a", Some(7), Some(7)).activity(), Some((7 * S, TimeSource::Added)));
    assert_eq!(e("/a", None, Some(3)).activity(), Some((3 * S, TimeSource::Modified)));
    assert_eq!(e("/a", Some(3), None).activity(), Some((3 * S, TimeSource::Added)));
    assert_eq!(e("/a", None, None).activity(), None);
}

#[test]
fn missing_times_go_last() {
    let v =
        vec![e("/z/none", None, None), e("/a/x", Some(1), None), e("/a/none", None, None), e("/a/y", Some(2), None)];
    assert_eq!(order(v.clone(), SortKey::Added, 10), ["/a/y", "/a/x", "/a/none", "/z/none"]);
    // 수정 시각 기준에서는 네 항목 모두 시각이 없어 경로 순
    assert_eq!(order(v, SortKey::Modified, 10), ["/a/none", "/a/x", "/a/y", "/z/none"]);
}

#[test]
fn ties_by_utf8_bytes() {
    // 'B'(0x42) < 'a'(0x61). 분해형 ‘가’(E1 84 80 …) < 완성형 ‘가’(EA B0 80).
    let nfc = "/d/\u{AC00}";
    let nfd = "/d/\u{1100}\u{1161}";
    let v = vec![e("/a/a", Some(5), None), e(nfc, Some(5), None), e("/a/B", Some(5), None), e(nfd, Some(5), None)];
    assert_eq!(order(v, SortKey::Added, 10), ["/a/B", "/a/a", nfd, nfc]);
}

#[test]
fn future_times_clamped_to_now() {
    // 미래 시각(9999)은 호출 시각(1000)으로 낮춰져 1000에 추가된 파일과 동률 → 경로 순.
    let v = vec![e("/b/future", None, Some(9999)), e("/a/now", Some(1000), None), e("/c/past", Some(500), None)];
    assert_eq!(order(v, SortKey::Activity, 1000), ["/a/now", "/b/future", "/c/past"]);
}

// ---- 제외 규칙

#[test]
fn candidates() {
    let cases = [
        ("report.pdf", true, false, false, true),
        (".DS_Store", true, false, false, false),
        ("flagged.txt", true, false, true, false),
        ("folder", false, false, false, false),
        ("link.pdf", false, true, false, false),
        ("movie.mp4.download", true, false, false, false),
        ("big.iso.CRDOWNLOAD", true, false, false, false),
        ("archive.zip.part", true, false, false, false),
        ("partial.parts", true, false, false, true),
        ("한글.Part", true, false, false, false),
    ];
    for (name, reg, link, hidden, want) in cases {
        assert_eq!(filter::is_candidate(name, reg, link, hidden), want, "{name}");
    }
}

// ---- 출처 폴더 표시

#[test]
fn labels() {
    assert_eq!(folder_labels(&["/Users/me/Downloads", "/Users/me/Desktop"]), ["Downloads", "Desktop"]);
    assert_eq!(folder_labels(&["/w/alpha/raw", "/w/beta/raw", "/x/Desktop"]), ["alpha/raw", "beta/raw", "Desktop"]);
    assert_eq!(folder_labels(&["/a/p/q/raw", "/b/p/q/raw"]), ["a/p/q/raw", "b/p/q/raw"]);
    assert_eq!(folder_labels(&["/"]), ["/"]);
}

// ---- 검색

fn idx() -> SearchIndex {
    SearchIndex::new([
        "Report.PDF",
        "연구 자료.pdf",
        "\u{1100}\u{1161}\u{11BC}\u{1100}\u{1161}\u{11BC}.txt", // 분해형 ‘강강’
        "한글 문서.hwpx",
        "café menu.png",
        "meeting \"draft\".md",
        "ＦＵＬＬ ｗｉｄｔｈ.txt",
    ])
}

#[test]
fn search_empty_query_keeps_all_in_order() {
    assert_eq!(idx().matches(""), [0, 1, 2, 3, 4, 5, 6]);
}

#[test]
fn search_case_insensitive() {
    assert_eq!(idx().matches("report.pdf"), [0]);
    assert_eq!(idx().matches(".PDF"), [0, 1]);
}

#[test]
fn search_normalization_insensitive() {
    assert_eq!(idx().matches("\u{AC15}"), [2]); // 완성형 ‘강’ → 분해형 이름
    assert_eq!(idx().matches("\u{110B}\u{1167}\u{11AB}"), [1]); // 분해형 ‘연’ → 완성형 이름
}

#[test]
fn search_composing_hangul() {
    assert_eq!(idx().matches("하"), [3]);
    assert_eq!(idx().matches("\u{314E}"), [3]); // 호환 자모 ‘ㅎ’
    assert_eq!(idx().matches("연구 자"), [1]);
}

#[test]
fn search_accents_and_compat() {
    assert_eq!(idx().matches("cafe"), [4]);
    assert_eq!(idx().matches("café"), [4]);
    assert!(SearchIndex::new(["cafe.txt"]).matches("café").is_empty());
    assert_eq!(idx().matches("full width"), [6]);
}

#[test]
fn search_punctuation_and_no_match() {
    assert_eq!(idx().matches("\"draft\""), [5]);
    assert!(idx().matches("없는이름").is_empty());
}

// ---- 경로 입력

#[test]
fn insertion_spec_example() {
    assert_eq!(
        insertion_text(&["/tmp/연구 자료.pdf", "/tmp/사진.png"]).unwrap(),
        r#""/tmp/연구 자료.pdf" "/tmp/사진.png""#
    );
}

#[test]
fn insertion_escaping_and_order() {
    assert_eq!(quote_posix(r#"/t/a "b"\c.txt"#), r#""/t/a \"b\"\\c.txt""#);
    assert_eq!(insertion_text(&["/b", "/a"]).unwrap(), r#""/b" "/a""#);
}

#[test]
fn insertion_rejects_empty_relative_and_control() {
    assert_eq!(insertion_text::<&str>(&[]), Err(InsertionError::Empty));
    assert_eq!(insertion_text(&["/ok", "rel/x"]), Err(InsertionError::NotAbsolute("rel/x".into())));
    for ch in ["\n", "\r", "\t", "\u{1B}", "\u{7F}", "\u{85}", "\u{2028}", "\u{2029}", "\u{0}"] {
        let bad = format!("/tmp/a{ch}b.txt");
        assert_eq!(insertion_text(&["/tmp/ok.txt", bad.as_str()]), Err(InsertionError::UnsafeCharacter(bad.clone())));
    }
    assert!(!contains_unsafe_character("/tmp/👩‍💻 메모.txt"));
}

#[test]
fn descend_rules() {
    use recentify_core::filter::should_descend;
    assert!(should_descend("src", false));
    assert!(should_descend("문서 모음", false));
    assert!(should_descend("build", false));
    assert!(should_descend("app", false), "a folder literally named like a suffix without the dot");
    assert!(!should_descend(".git", false));
    assert!(!should_descend("Library", true), "flagged hidden");
    assert!(!should_descend("node_modules", false));
    assert!(!should_descend("__pycache__", false));
    assert!(!should_descend("Tool.app", false));
    assert!(!should_descend("Proj.XCODEPROJ", false));
}

#[test]
fn location_labels() {
    use recentify_core::labels::location;
    assert_eq!(location("proj", "/u/dev/proj", "/u/dev/proj/a.txt"), "proj");
    assert_eq!(location("proj", "/u/dev/proj/", "/u/dev/proj/docs/specs/a.txt"), "proj/docs/specs");
    assert_eq!(location("proj", "/u/dev/proj", "/u/dev/project/a.txt"), "proj", "not under the folder");
    assert_eq!(location("다운로드", "/u/다운로드", "/u/다운로드/하위 폴더/a.txt"), "다운로드/하위 폴더");
}

#[test]
fn search_hit_maps_back_to_characters() {
    use recentify_core::search::hit;
    assert_eq!(hit("Report.PDF", "port"), Some((2, 4)));
    assert_eq!(hit("Report.PDF", ".pdf"), Some((6, 4)));
    assert_eq!(hit("회의록.docx", "의록"), Some((1, 2)));
    // 조합 중인 ‘하’는 ‘한’의 앞 자모와 일치한다. 구간은 그 글자 하나다.
    assert_eq!(hit("한글 문서.txt", "하"), Some((0, 1)));
    // 분해형으로 저장된 이름에서는 자모 하나가 글자 하나다. 완성형 ‘강’은 자모 세 개에 걸친다.
    assert_eq!(hit("\u{1100}\u{1161}\u{11BC}.txt", "\u{AC15}"), Some((0, 3)));
    assert_eq!(hit("notes.md", "zzz"), None);
    assert_eq!(hit("notes.md", ""), None);
}

/// 홈 폴더 아래만 `~`로 줄인다. 이름이 홈 폴더로 시작할 뿐인 다른 폴더는 그대로 둔다.
#[test]
fn home_is_shortened_only_at_a_folder_boundary() {
    use recentify_core::labels::home_relative;
    assert_eq!(home_relative("/Users/ann/dev/a.txt", "/Users/ann"), "~/dev/a.txt");
    assert_eq!(home_relative("/Users/ann", "/Users/ann"), "~");
    assert_eq!(home_relative("/Users/ann/dev", "/Users/ann/"), "~/dev");
    assert_eq!(home_relative("/Users/annkim/a.txt", "/Users/ann"), "/Users/annkim/a.txt");
    assert_eq!(home_relative("/tmp/a.txt", "/Users/ann"), "/tmp/a.txt");
    assert_eq!(home_relative("/tmp/a.txt", ""), "/tmp/a.txt");
}

/// 모든 앱에서 종료, 창 닫기, 붙여넣기를 가로채는 조합은 팝업을 여는 키로 받지 않는다.
#[test]
fn hotkeys_that_would_take_over_quit_close_and_paste_are_reserved() {
    use recentify_core::hotkey::Hotkey;
    for combo in ["cmd+q", "cmd+w", "cmd+v"] {
        assert!(Hotkey::parse(combo).unwrap().is_reserved(), "{combo}");
    }
    for combo in ["cmd+d", "alt+r", "cmd+shift+v", "ctrl+w", "cmd+alt+q", "cmd+c"] {
        assert!(!Hotkey::parse(combo).unwrap().is_reserved(), "{combo}");
    }
}
