//! 설정 파일 테스트. 전용 임시 폴더만 쓴다.

use recentify_core::config::{self, Added, Config, ConfigError};
use recentify_core::scan::Folder;
use recentify_core::SortKey;
use std::fs;
use std::path::PathBuf;
use std::sync::atomic::{AtomicUsize, Ordering};

struct Tmp(PathBuf);
impl Tmp {
    fn new() -> Tmp {
        static N: AtomicUsize = AtomicUsize::new(0);
        let p = std::env::temp_dir().join(format!(
            "recentify-cfg-{}-{}",
            std::process::id(),
            N.fetch_add(1, Ordering::SeqCst)
        ));
        fs::create_dir_all(&p).unwrap();
        Tmp(fs::canonicalize(p).unwrap())
    }
}
impl Drop for Tmp {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}

#[test]
fn missing_file_means_never_configured() {
    let t = Tmp::new();
    assert_eq!(config::load(&t.0.join("nope/config.json")), Ok(None));
}

#[test]
fn round_trip_keeps_folders_flags_sort_and_odd_names() {
    let t = Tmp::new();
    let file = t.0.join("deep/dir/config.json");
    let odd = t.0.join("한글 \"따옴표\" \\ 역슬래시");
    let mut c = Config::default();
    assert_eq!(c.add(&t.0.join("a"), false), Added::New);
    assert_eq!(c.add(&odd, true), Added::New);
    c.sort = SortKey::Modified;
    config::save(&file, &c).unwrap();
    let back = config::load(&file).unwrap().unwrap();
    assert_eq!(back, c);
    assert_eq!(back.folders, [Folder::flat(t.0.join("a")), Folder::tree(&odd)]);
    // 임시 파일이 남지 않는다
    let left: Vec<_> = fs::read_dir(file.parent().unwrap()).unwrap().flatten().map(|e| e.file_name()).collect();
    assert_eq!(left, ["config.json"]);
}

#[test]
fn emptied_list_stays_empty() {
    let t = Tmp::new();
    let file = t.0.join("config.json");
    let home = t.0.join("home");
    let mut c = config::initial(&home);
    assert_eq!(c.folders.len(), 2);
    assert!(c.remove(&home.join("Downloads")));
    assert!(c.remove(&home.join("Desktop")));
    assert!(!c.remove(&home.join("Desktop")));
    config::save(&file, &c).unwrap();
    assert_eq!(config::load(&file).unwrap().unwrap().folders, []);
}

/// 설정 파일을 다른 곳의 파일로 연결해 두었으면(dotfiles 등) 저장해도 연결이 유지되고, 연결된 파일이 바뀐다.
#[test]
fn saving_through_a_symlink_keeps_the_link() {
    let t = Tmp::new();
    let real = t.0.join("dotfiles/recentify.json");
    fs::create_dir_all(real.parent().unwrap()).unwrap();
    config::save(&real, &Config::default()).unwrap();
    let link = t.0.join("app/config.json");
    fs::create_dir_all(link.parent().unwrap()).unwrap();
    std::os::unix::fs::symlink(&real, &link).unwrap();

    let mut c = config::load(&link).unwrap().unwrap();
    assert_eq!(c.add(&t.0.join("watched"), false), Added::New);
    config::save(&link, &c).unwrap();

    assert!(fs::symlink_metadata(&link).unwrap().file_type().is_symlink(), "the link is still a link");
    assert_eq!(config::load(&real).unwrap().unwrap().folders.len(), 1, "the linked file was written");
    assert!(fs::read_dir(link.parent().unwrap()).unwrap().count() == 1, "no temporary file left beside the link");
}

#[test]
fn same_folder_is_not_added_twice() {
    let t = Tmp::new();
    let real = t.0.join("real");
    fs::create_dir_all(real.join("sub")).unwrap();
    let alias = t.0.join("alias");
    std::os::unix::fs::symlink(&real, &alias).unwrap();
    let mut c = Config::default();
    assert_eq!(c.add(&real, false), Added::New);
    assert_eq!(c.add(&real.join("sub/.."), false), Added::Unchanged);
    assert_eq!(c.add(&alias, false), Added::Unchanged);
    assert_eq!(c.add(&alias, true), Added::Updated, "same folder, flag changes");
    assert_eq!(c.folders, [Folder::tree(&real)], "first spelling is kept");
    assert!(c.remove(&alias));
    assert!(c.folders.is_empty());
}

#[test]
fn parse_defaults_and_rejects_bad_input() {
    let c = Config::parse(r#"{"folders":[{"path":"/a/b/../c/"},{"path":"/a/c","recursive":true}]}"#).unwrap();
    assert_eq!(c.folders, [Folder::flat("/a/c")], "normalised, duplicates dropped, first wins");
    assert_eq!(c.sort, SortKey::Activity);

    assert_eq!(Config::parse("{}").unwrap(), Config::default());
    for bad in [
        "",
        "[]",
        r#"{"folders":[{"path":"relative/path"}]}"#,
        r#"{"folders":[{"recursive":true}]}"#,
        r#"{"folders":[{"path":"/a","recursive":"yes"}]}"#,
        r#"{"folders":"/a"}"#,
        r#"{"sort":"newest"}"#,
        r#"{"version":"1"}"#,
    ] {
        assert!(matches!(Config::parse(bad), Err(ConfigError::Invalid(_))), "{bad}");
    }
    assert_eq!(Config::parse(r#"{"version":2,"folders":[]}"#), Err(ConfigError::Newer(2)));
}

/// 언어 설정: 없으면 시스템 설정을 따르고, 그때는 파일에 적지 않는다.
#[test]
fn language_defaults_to_system_and_round_trips() {
    use recentify_core::lang::Language;
    assert_eq!(Config::parse("{}").unwrap().language, Language::System);
    assert!(!Config::default().to_json().contains("language"), "default is not written");
    for (name, lang) in [("en", Language::En), ("ko", Language::Ko), ("ja", Language::Ja)] {
        let c = Config::parse(&format!(r#"{{"language":"{name}"}}"#)).unwrap();
        assert_eq!(c.language, lang);
        assert_eq!(Config::parse(&c.to_json()).unwrap(), c);
    }
    assert_eq!(Config::parse(r#"{"language":"system"}"#).unwrap().language, Language::System);
    assert!(matches!(Config::parse(r#"{"language":"fr"}"#), Err(ConfigError::Invalid(_))));
    assert!(matches!(Config::parse(r#"{"language":1}"#), Err(ConfigError::Invalid(_))));
}

/// ‘시스템 설정 따름’이면 선호 언어 첫째가 한국어면 한국어, 일본어면 일본어, 그 밖에는 영어다.
#[test]
fn system_language_follows_only_the_first_preference() {
    use recentify_core::lang::{resolve, Lang, Language};
    let p = |v: &[&str]| v.iter().map(|s| s.to_string()).collect::<Vec<_>>();
    assert_eq!(resolve(Language::System, &p(&["ko-KR", "en-US"])), Lang::Ko);
    assert_eq!(resolve(Language::System, &p(&["ko"])), Lang::Ko);
    assert_eq!(resolve(Language::System, &p(&["ko_KR.UTF-8"])), Lang::Ko);
    assert_eq!(resolve(Language::System, &p(&["en-US", "ko-KR"])), Lang::En);
    assert_eq!(resolve(Language::System, &p(&["ja-JP", "ko-KR"])), Lang::Ja);
    assert_eq!(resolve(Language::System, &p(&["ja"])), Lang::Ja);
    assert_eq!(resolve(Language::System, &p(&["ja_JP.UTF-8"])), Lang::Ja);
    assert_eq!(resolve(Language::System, &p(&["en-US", "ja-JP"])), Lang::En);
    assert_eq!(
        resolve(Language::System, &p(&["fr-FR", "ja-JP"])),
        Lang::En,
        "첫째가 없는 언어면 둘째를 보지 않고 영어다"
    );
    assert_eq!(resolve(Language::System, &p(&["jam-JM"])), Lang::En);
    assert_eq!(
        resolve(Language::System, &p(&["kok-IN"])),
        Lang::En,
        "다른 언어의 코드가 ko로 시작해도 한국어가 아니다"
    );
    assert_eq!(resolve(Language::System, &[]), Lang::En);
    assert_eq!(resolve(Language::En, &p(&["ko-KR"])), Lang::En);
    assert_eq!(resolve(Language::Ko, &p(&["en-US"])), Lang::Ko);
    assert_eq!(resolve(Language::Ja, &p(&["ko-KR"])), Lang::Ja);
}

#[test]
fn menu_bar_icon_defaults_on_and_round_trips() {
    assert!(Config::parse("{}").unwrap().menu_bar_icon);
    let off = Config::parse(r#"{"menu_bar_icon":false}"#).unwrap();
    assert!(!off.menu_bar_icon);
    assert_eq!(Config::parse(&off.to_json()).unwrap(), off);
    assert!(!Config::default().to_json().contains("menu_bar_icon"), "default is not written");
    assert!(matches!(Config::parse(r#"{"menu_bar_icon":"no"}"#), Err(ConfigError::Invalid(_))));
}

#[test]
fn unknown_keys_survive_a_rewrite() {
    let c = Config::parse(r#"{"version":1,"language":"ko","folders":[]}"#).unwrap();
    let again = Config::parse(&c.to_json()).unwrap();
    assert_eq!(again, c);
    assert!(c.to_json().contains("\"language\": \"ko\""));
}

#[test]
fn broken_file_is_an_error_and_is_left_alone() {
    let t = Tmp::new();
    let file = t.0.join("config.json");
    fs::write(&file, "{ not json").unwrap();
    assert!(matches!(config::load(&file), Err(ConfigError::Invalid(_))));
    assert_eq!(fs::read_to_string(&file).unwrap(), "{ not json");
}

#[test]
fn hotkey_notation_parses_and_prints() {
    use recentify_core::hotkey::{Hotkey, Key};
    let e = Hotkey::parse("cmd+e").unwrap();
    assert_eq!(e, Hotkey { ctrl: false, alt: false, cmd: true, shift: false, key: Key::Char('e') });
    assert_eq!((e.name().as_str(), e.label().as_str()), ("cmd+e", "⌘E"));
    assert_eq!(Hotkey::default().name(), "alt+r");
    assert_eq!(Hotkey::default().label(), "⌥R");
    let u = Hotkey::parse("cmd+shift+u").unwrap();
    assert_eq!((u.name().as_str(), u.label().as_str()), ("cmd+shift+u", "⌘⇧U"));
    // 여러 표기를 같은 조합으로 읽는다.
    for text in ["alt+r", "Option+R", "opt+r", "⌥R", " alt + r ", "alt-r"] {
        assert_eq!(Hotkey::parse(text).unwrap(), Hotkey::default(), "{text}");
    }
    for text in ["cmd+shift+u", "Shift+Command+U", "⌘⇧U", " cmd + shift + u ", "cmd-shift-u"] {
        assert_eq!(Hotkey::parse(text).unwrap(), u, "{text}");
    }
    for (text, label) in [("alt+space", "⌥Space"), ("ctrl+option+tab", "⌃⌥Tab"), ("cmd+esc", "⌘Esc"), ("cmd+`", "⌘`")]
    {
        let h = Hotkey::parse(text).unwrap();
        assert_eq!(h.label(), label);
        assert_eq!(Hotkey::parse(&h.name()).unwrap(), h);
    }
    // 평소 입력을 가로채는 조합과 모르는 키는 받지 않는다.
    for bad in ["e", "shift+e", "cmd", "cmd+e+r", "cmd+f13", "cmd+한", ""] {
        assert!(Hotkey::parse(bad).is_err(), "{bad}");
    }
}

#[test]
fn hotkey_defaults_and_round_trips() {
    use recentify_core::hotkey::Hotkey;
    let c = Config::parse(r#"{"version":1}"#).unwrap();
    assert_eq!(c.hotkey, Hotkey::default());
    assert!(!c.to_json().contains("hotkey"), "기본값은 파일에 적지 않는다");
    let c = Config::parse(r#"{"version":1,"hotkey":"⌘E"}"#).unwrap();
    assert_eq!(c.hotkey.label(), "⌘E");
    assert!(c.to_json().contains(r#""hotkey": "cmd+e""#));
    assert_eq!(Config::parse(&c.to_json()).unwrap(), c);
    assert!(matches!(Config::parse(r#"{"hotkey":"e"}"#), Err(ConfigError::Invalid(_))));
    assert!(matches!(Config::parse(r#"{"hotkey":5}"#), Err(ConfigError::Invalid(_))));
}

/// 폴더 그룹: 폴더마다 1~9, 처음 값 1. 1은 파일에 적지 않는다. 마지막에 고른 그룹도 저장한다.
#[test]
fn folder_groups_default_to_one_and_round_trip() {
    let c = Config::parse(
        r#"{"active_group":2,"folders":[{"path":"/a/Downloads"},{"path":"/a/Desktop"},{"path":"/w/d1","recursive":true,"group":2}]}"#,
    )
    .unwrap();
    assert_eq!(c.folders.iter().map(|f| f.group).collect::<Vec<_>>(), vec![1, 1, 2]);
    assert_eq!((c.groups(), c.active_group, c.shown_group()), (vec![1, 2], 2, 2));
    assert_eq!(c.folders_in(2).len(), 1);
    let text = c.to_json();
    assert!(text.contains(r#""active_group": 2"#) && text.contains(r#""group": 2"#), "{text}");
    assert_eq!(text.matches("\"group\"").count(), 1, "그룹 1은 적지 않는다: {text}");
    assert_eq!(Config::parse(&text).unwrap(), c);

    // 나누지 않은 설정은 전과 같은 파일이 된다.
    let plain = Config::parse(r#"{"folders":[{"path":"/a/Downloads"}]}"#).unwrap();
    assert_eq!((plain.groups(), plain.active_group, plain.shown_group()), (vec![1], 1, 1));
    assert!(!plain.to_json().contains("group"), "{}", plain.to_json());

    // 그룹을 바꾼다. 범위 밖과 모르는 폴더는 거절한다.
    let mut c = c;
    assert!(c.set_group(std::path::Path::new("/a/Desktop"), 3));
    assert_eq!(c.groups(), vec![1, 2, 3]);
    assert!(!c.set_group(std::path::Path::new("/a/Desktop"), 10));
    assert!(!c.set_group(std::path::Path::new("/a/Desktop"), 0));
    assert!(!c.set_group(std::path::Path::new("/nowhere"), 2));
    // 새로 더한 폴더는 그룹 1이고, 이미 있는 폴더를 다시 더해도 그룹은 그대로다.
    c.add(std::path::Path::new("/a/new"), true);
    c.add(std::path::Path::new("/w/d1"), false);
    assert_eq!(c.folders.iter().map(|f| f.group).collect::<Vec<_>>(), vec![1, 3, 2, 1]);

    // 마지막에 고른 그룹에 폴더가 없으면 폴더가 있는 가장 앞 그룹으로 연다.
    c.active_group = 2;
    c.remove(std::path::Path::new("/w/d1"));
    assert_eq!((c.groups(), c.shown_group()), (vec![1, 3], 1));
    c.remove(std::path::Path::new("/a/Downloads"));
    c.remove(std::path::Path::new("/a/new"));
    assert_eq!((c.groups(), c.shown_group()), (vec![3], 3));
    assert_eq!(Config::default().shown_group(), 1);

    // 잘못된 값은 읽지 않는다.
    for bad in [
        r#"{"active_group":10}"#,
        r#"{"active_group":"2"}"#,
        r#"{"folders":[{"path":"/a","group":0}]}"#,
        r#"{"folders":[{"path":"/a","group":1.5}]}"#,
    ] {
        assert!(matches!(Config::parse(bad), Err(ConfigError::Invalid(_))), "{bad}");
    }
}

/// 제외한 하위 폴더: 폴더마다 상대 경로로 적고, 없으면 적지 않는다.
#[test]
fn excluded_subfolders_round_trip_and_are_normalized() {
    let mut c = Config::parse(
        r#"{"folders":[{"path":"/p/proj","recursive":true,"exclude":["./logs/","build//out","logs"]},{"path":"/p/dl"}]}"#,
    )
    .unwrap();
    assert_eq!(c.folders[0].exclude, ["logs", "build/out"]);
    assert!(c.folders[1].exclude.is_empty());

    // 더하고 빼기. 같은 것을 다시 더하면 그대로다.
    let proj = std::path::Path::new("/p/proj");
    assert_eq!(c.exclude(proj, "tmp/"), Some(true));
    assert_eq!(c.exclude(proj, "tmp"), Some(false));
    assert_eq!(c.exclude(proj, "../outside"), None);
    assert_eq!(c.exclude(proj, ""), None);
    assert_eq!(c.exclude(std::path::Path::new("/p/unknown"), "x"), None);
    assert!(c.include(proj, "logs"));
    assert!(!c.include(proj, "logs"));
    assert_eq!(c.folders[0].exclude, ["build/out", "tmp"]);

    let text = c.to_json();
    assert_eq!(Config::parse(&text).unwrap(), c);
    assert_eq!(text.matches("\"exclude\"").count(), 1, "folders without exclusions do not write the key");

    // 밖을 가리키는 경로와 글자가 아닌 값은 읽기 오류다.
    for bad in [r#"["../x"]"#, r#"[""]"#, r#"[1]"#, r#""logs""#] {
        let text = format!(r#"{{"folders":[{{"path":"/p/proj","exclude":{bad}}}]}}"#);
        assert!(matches!(Config::parse(&text), Err(ConfigError::Invalid(_))), "{bad}");
    }
}

/// 팝업 안의 키: 기본과 다른 것만 적고, 쓸 수 없는 조합은 읽기 오류다.
#[test]
fn popup_keys_round_trip_and_reject_unusable_chords() {
    use recentify_core::hotkey::Hotkey;
    use recentify_core::keys::{Action, Chord, ChordKey, KeyError, Keymap};

    // 기본 조합과 화면 표기.
    let keys = Keymap::default();
    let labels: Vec<String> = Action::ALL.iter().map(|a| keys.get(*a).label()).collect();
    assert_eq!(labels, ["↩", "tab", "⇧tab", "⌘↩", "⌘R", "⌘C", "⌘⇧C", "⌘T", "⌘,"]);
    for a in Action::ALL {
        let c = a.default_chord();
        assert_eq!((Chord::parse(&c.name()), c.usable(None), keys.action_for(&c)), (Ok(c), Ok(()), Some(a)));
    }
    assert!(!Config::default().to_json().contains("keys"));

    // 바꾼 것만 파일에 적고 그대로 다시 읽는다.
    let mut c = Config::default();
    let e = Chord::parse("cmd+e").unwrap();
    assert_eq!(c.keys.assign(Action::Reveal, e, None), Ok(None));
    let text = c.to_json();
    assert!(text.contains(r#""reveal": "cmd+e""#) && !text.contains("insert"), "{text}");
    let back = Config::parse(&text).unwrap();
    assert_eq!((back.keys.get(Action::Reveal), back.keys.action_for(&e)), (e, Some(Action::Reveal)));
    assert_eq!(back.keys.action_for(&Chord::cmd(ChordKey::Char('r'))), None, "옛 조합은 비어 있다");

    // 다른 동작이 쓰는 조합을 고르면 둘을 맞바꾼다: ↩로 열고 ⌘↩로 넣기.
    assert_eq!(c.keys.assign(Action::Open, Chord::plain(ChordKey::Return), None), Ok(Some(Action::Insert)));
    assert_eq!((c.keys.get(Action::Open).label(), c.keys.get(Action::Insert).label()), ("↩".into(), "⌘↩".into()));
    assert_eq!(Config::parse(&c.to_json()).unwrap().keys, c.keys);
    // 기본으로 되돌리면 파일에서 사라진다.
    c.keys.reset();
    assert!(c.keys.is_default() && !c.to_json().contains("keys"));

    // 쓸 수 없는 조합: ⌘ 없는 글자, ⌥↩, 고정 조합, 전역 단축키와 같은 조합.
    let mut keys = Keymap::default();
    for (text, why) in [
        ("e", KeyError::NeedsCommand),
        ("alt+return", KeyError::NeedsCommand),
        ("ctrl+j", KeyError::NeedsCommand),
        ("cmd+1", KeyError::Reserved),
        ("cmd+v", KeyError::Reserved),
    ] {
        assert_eq!(keys.assign(Action::Open, Chord::parse(text).unwrap(), None), Err(why), "{text}");
    }
    let hotkey = Hotkey::parse("cmd+d").unwrap();
    assert_eq!(keys.assign(Action::Open, Chord::parse("cmd+d").unwrap(), Some(&hotkey)), Err(KeyError::Hotkey));
    assert!(keys.is_default());
    // 거꾸로, 전역 단축키로 쓰려는 조합을 팝업 동작이 쓰고 있는지도 안다.
    assert_eq!(keys.action_for_hotkey(&Hotkey::parse("cmd+r").unwrap()), Some(Action::Reveal));
    assert_eq!(keys.action_for_hotkey(&hotkey), None);
    assert_eq!(keys.assign(Action::Open, Chord::parse("cmd+shift+1").unwrap(), None), Ok(None));
    assert_eq!(keys.assign(Action::Insert, Chord::parse("shift+return").unwrap(), None), Ok(None));

    for bad in [
        r#"{"keys":{"fly":"cmd+e"}}"#,
        r#"{"keys":{"open":"e"}}"#,
        r#"{"keys":{"open":"cmd+f13"}}"#,
        r#"{"keys":{"open":"cmd+1"}}"#,
        r#"{"keys":{"open":"cmd+r"}}"#,
        r#"{"keys":{"open":7}}"#,
        r#"{"keys":"cmd+e"}"#,
    ] {
        assert!(matches!(Config::parse(bad), Err(ConfigError::Invalid(_))), "{bad}");
    }
}
