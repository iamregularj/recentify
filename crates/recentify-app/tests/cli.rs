//! 명령줄 테스트. 앱 창을 띄우지 않는다. 설정 파일은 RECENTIFY_CONFIG로 전용 임시 폴더에 둔다.

use std::fs;
use std::path::{Path, PathBuf};
use std::process::Command;
use std::sync::atomic::{AtomicUsize, Ordering};

struct Env {
    root: PathBuf,
    /// 출력 언어. 문구를 검사하므로 실행 환경의 언어와 상관없이 고정한다.
    lang: &'static str,
}

impl Env {
    fn new() -> Env {
        static N: AtomicUsize = AtomicUsize::new(0);
        let p = std::env::temp_dir().join(format!(
            "recentify-cli-{}-{}",
            std::process::id(),
            N.fetch_add(1, Ordering::SeqCst)
        ));
        fs::create_dir_all(p.join("home/Downloads")).unwrap();
        fs::create_dir_all(p.join("home/Desktop")).unwrap();
        Env { root: fs::canonicalize(p).unwrap(), lang: "ko" }
    }
    fn config(&self) -> PathBuf {
        self.root.join("cfg/config.json")
    }
    fn dir(&self, name: &str) -> PathBuf {
        let p = self.root.join(name);
        fs::create_dir_all(&p).unwrap();
        p
    }
    /// (종료 코드, stdout, stderr)
    fn run(&self, args: &[&str]) -> (i32, String, String) {
        let out = Command::new(env!("CARGO_BIN_EXE_recentify"))
            .args(args)
            .env("RECENTIFY_CONFIG", self.config())
            .env("HOME", self.root.join("home"))
            .env("RECENTIFY_LANG", self.lang)
            .env_remove("RECENTIFY_FOLDERS")
            .output()
            .unwrap();
        (
            out.status.code().unwrap_or(-1),
            String::from_utf8_lossy(&out.stdout).into_owned(),
            String::from_utf8_lossy(&out.stderr).into_owned(),
        )
    }
}

impl Drop for Env {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.root);
    }
}

fn s(p: &Path) -> &str {
    p.to_str().unwrap()
}

#[test]
fn first_list_shows_initial_proposal_without_writing() {
    let e = Env::new();
    let (code, out, _) = e.run(&["folders"]);
    assert_eq!(code, 0);
    assert!(out.contains("처음 제안"));
    assert!(out.contains(s(&e.root.join("home/Downloads"))) && out.contains(s(&e.root.join("home/Desktop"))));
    assert!(!e.config().exists(), "listing must not create the file");
}

#[test]
fn add_update_remove_and_empty_list_persist() {
    let e = Env::new();
    let proj = e.dir("work/프로젝트 \"A\"");

    // 추가하는 폴더는 하위 폴더까지 포함하는 것이 기본이다
    let (code, out, _) = e.run(&["folders", "add", s(&proj)]);
    assert_eq!(code, 0, "{out}");
    assert!(out.contains("등록했습니다") && out.contains("하위 폴더 포함"));
    let (_, list, _) = e.run(&["folders"]);
    let lines: Vec<&str> = list.lines().collect();
    assert_eq!(lines.len(), 3, "initial two plus the new one: {list}");
    assert_eq!(lines[2], format!("{}  (하위 폴더 포함)", s(&proj)));

    // 같은 폴더를 다른 표기로 다시 넣으면 늘지 않고 옵션만 바뀐다
    let (code, out, _) = e.run(&["folders", "add", &format!("{}/.", s(&proj)), "--flat"]);
    assert_eq!(code, 0);
    assert!(out.contains("바로 아래 파일만"), "{out}");
    let (_, out, _) = e.run(&["folders", "add", "--flat", s(&proj)]);
    assert!(out.contains("이미 등록"), "{out}");
    // 예전 표기도 받는다
    let (code, out, _) = e.run(&["folders", "add", s(&proj), "--recursive"]);
    assert_eq!(code, 0);
    assert!(out.contains("하위 폴더를 포함하도록"), "{out}");
    assert_eq!(e.run(&["folders"]).1.lines().count(), 3);

    // 모두 빼면 빈 목록이 유지된다(기본 폴더를 되살리지 않는다)
    for p in [proj.clone(), e.root.join("home/Downloads"), e.root.join("home/Desktop")] {
        assert_eq!(e.run(&["folders", "remove", s(&p)]).0, 0);
    }
    let (code, out, _) = e.run(&["folders"]);
    assert_eq!(code, 0);
    assert!(out.contains("등록한 폴더가 없습니다") && !out.contains("처음 제안"), "{out}");
    let (code, _, err) = e.run(&["folders", "remove", s(&proj)]);
    assert_eq!(code, 1);
    assert!(err.contains("등록되어 있지 않습니다"));
}

#[test]
fn add_rejects_missing_paths_and_files() {
    let e = Env::new();
    let (code, _, err) = e.run(&["folders", "add", s(&e.root.join("nope"))]);
    assert_eq!(code, 1, "{err}");
    let file = e.root.join("a.txt");
    fs::write(&file, "x").unwrap();
    let (code, _, err) = e.run(&["folders", "add", s(&file)]);
    assert_eq!(code, 1);
    assert!(err.contains("폴더가 아닙니다"));
    assert!(!e.config().exists());
}

#[test]
fn removed_folder_on_disk_is_reported_in_list() {
    let e = Env::new();
    let gone = e.dir("gone");
    assert_eq!(e.run(&["folders", "add", s(&gone)]).0, 0);
    fs::remove_dir(&gone).unwrap();
    let (code, out, _) = e.run(&["folders"]);
    assert_eq!(code, 0);
    assert!(out.lines().any(|l| l.starts_with(s(&gone)) && l.ends_with("[폴더 없음]")), "{out}");
}

#[test]
fn broken_config_is_reported_and_never_overwritten() {
    let e = Env::new();
    fs::create_dir_all(e.config().parent().unwrap()).unwrap();
    fs::write(e.config(), "{ broken").unwrap();
    let d = e.dir("d");
    for args in [vec!["folders"], vec!["folders", "add", s(&d)], vec!["folders", "remove", s(&d)]] {
        let (code, _, err) = e.run(&args);
        assert_eq!(code, 1, "{args:?}");
        assert!(err.contains("설정 파일을 읽지 못"), "{err}");
    }
    assert_eq!(fs::read_to_string(e.config()).unwrap(), "{ broken");
}

#[test]
fn usage_errors_exit_2_and_help_exits_0() {
    let e = Env::new();
    for args in [
        vec!["nonsense"],
        vec!["folders", "add"],
        vec!["folders", "add", "--recursive"],
        vec!["folders", "add", "--flat"],
        vec!["folders", "add", "x", "--flat", "-r"],
        vec!["folders", "remove"],
    ] {
        assert_eq!(e.run(&args).0, 2, "{args:?}");
    }
    let (code, out, _) = e.run(&["--help"]);
    assert_eq!(code, 0);
    assert!(out.contains("recentify folders add"));
    assert!(e.run(&["--version"]).1.starts_with("recentify "));
}

#[test]
fn hotkey_shows_sets_and_rejects() {
    let env = Env::new();
    let (code, out, _) = env.run(&["hotkey"]);
    assert_eq!((code, out.trim()), (0, "⌥R  (alt+r)"));
    assert!(!env.config().exists(), "보기만 해서는 파일을 만들지 않는다");

    let (code, out, _) = env.run(&["hotkey", "cmd+e"]);
    assert_eq!(code, 0);
    assert!(out.contains("⌘E") && out.contains("다시 실행"), "{out}");
    let saved = fs::read_to_string(env.config()).unwrap();
    assert!(saved.contains(r#""hotkey": "cmd+e""#), "{saved}");
    // 처음 저장할 때 처음 제안한 폴더도 함께 남는다.
    assert!(saved.contains("Downloads") && saved.contains("Desktop"), "{saved}");
    assert_eq!(env.run(&["hotkey"]).1.trim(), "⌘E  (cmd+e)");
    assert!(env.run(&["hotkey", "⌘E"]).1.contains("이미"));

    // 받지 않는 조합은 설정을 바꾸지 않는다.
    for bad in ["e", "shift+e", "cmd+f13"] {
        let (code, _, err) = env.run(&["hotkey", bad]);
        assert_eq!(code, 1, "{bad}");
        assert!(err.contains("단축키를 읽지 못했습니다"), "{err}");
    }
    assert_eq!(env.run(&["hotkey"]).1.trim(), "⌘E  (cmd+e)");
    assert_eq!(env.run(&["hotkey", "cmd+e", "extra"]).0, 2);

    // 기본값으로 돌리면 파일에서 항목이 빠진다.
    assert_eq!(env.run(&["hotkey", "alt+r"]).0, 0);
    assert!(!fs::read_to_string(env.config()).unwrap().contains("hotkey"));
}

/// 출력은 화면 언어를 따른다. 설정 파일의 language도 같은 효과다.
#[test]
fn output_follows_the_language() {
    let mut env = Env::new();
    env.lang = "en";
    let (code, out, _) = env.run(&["--help"]);
    assert_eq!(code, 0);
    assert!(out.starts_with("Usage:") && out.contains("recentify folders add <folder>"), "{out}");
    let (_, out, _) = env.run(&["folders"]);
    assert!(out.contains("No settings saved yet"), "{out}");
    let proj = env.dir("work/app");
    let (code, out, _) = env.run(&["folders", "add", proj.to_str().unwrap()]);
    assert_eq!(code, 0);
    assert!(out.contains("Now watching") && out.contains("(with subfolders)"), "{out}");
    let (code, _, err) = env.run(&["hotkey", "shift+e"]);
    assert_eq!(code, 1);
    assert!(err.contains("Could not read the hotkey") && err.contains("is required"), "{err}");
    assert!(!err.chars().any(|c| ('가'..='힣').contains(&c)), "영어 출력에 한국어가 섞이지 않는다: {err}");

    // RECENTIFY_LANG=system이면 설정 파일의 language를 따른다.
    env.lang = "system";
    let saved = fs::read_to_string(env.config()).unwrap();
    fs::write(env.config(), saved.replacen('{', "{\n  \"language\": \"en\",", 1)).unwrap();
    assert!(env.run(&["--help"]).1.starts_with("Usage:"));
    let saved = fs::read_to_string(env.config()).unwrap();
    fs::write(env.config(), saved.replace("\"language\": \"en\"", "\"language\": \"ko\"")).unwrap();
    assert!(env.run(&["--help"]).1.starts_with("사용법:"));

    // 일본어.
    env.lang = "ja";
    let (code, out, _) = env.run(&["--help"]);
    assert_eq!(code, 0);
    assert!(out.starts_with("使い方:") && out.contains("recentify folders add <フォルダ>"), "{out}");
    assert!(env.run(&["folders"]).1.contains("サブフォルダを含む"));
    let (code, _, err) = env.run(&["hotkey", "shift+e"]);
    assert_eq!(code, 1);
    assert!(err.contains("ショートカットを読み取れませんでした") && err.contains("が必要です"), "{err}");
    assert!(!err.chars().any(|c| ('가'..='힣').contains(&c)), "일본어 출력에 한국어가 섞이지 않는다: {err}");
}

/// 폴더 그룹: --group으로 정하고, 나눴을 때만 목록에 번호가 나온다.
#[test]
fn folders_can_be_put_in_groups() {
    let env = Env::new();
    let (a, b) = (env.dir("work/a"), env.dir("work/b"));
    assert_eq!(env.run(&["folders", "add", a.to_str().unwrap()]).0, 0);
    assert!(!env.run(&["folders"]).1.contains("[1]"), "나누지 않았으면 번호를 적지 않는다");
    let (code, out, _) = env.run(&["folders", "add", b.to_str().unwrap(), "--group", "2"]);
    assert_eq!(code, 0);
    assert!(out.contains("등록했습니다") && out.contains("그룹 2"), "{out}");
    let saved = fs::read_to_string(env.config()).unwrap();
    assert_eq!(saved.matches("\"group\": 2").count(), 1, "{saved}");
    let (_, out, _) = env.run(&["folders"]);
    assert!(out.contains(&format!("[1] {}", a.display())) && out.contains(&format!("[2] {}", b.display())), "{out}");

    // 이미 등록한 폴더의 그룹만 바꾼다. 옵션의 자리는 상관없다.
    let (code, out, _) = env.run(&["folders", "add", "--group", "3", a.to_str().unwrap()]);
    assert_eq!(code, 0);
    assert!(out.contains("이미 등록") && out.contains("그룹 3"), "{out}");
    assert!(fs::read_to_string(env.config()).unwrap().contains("\"group\": 3"));

    // 1~9가 아니거나 값이 없으면 받지 않고 설정을 바꾸지 않는다.
    let before = fs::read_to_string(env.config()).unwrap();
    for bad in [vec!["--group", "10"], vec!["--group", "0"], vec!["--group", "x"], vec!["--group"]] {
        let mut args = vec!["folders", "add", b.to_str().unwrap()];
        args.extend(bad.iter());
        assert_eq!(env.run(&args).0, 2, "{bad:?}");
    }
    assert_eq!(fs::read_to_string(env.config()).unwrap(), before);
}

/// 제외한 하위 폴더: 상대 경로로도 절대 경로로도 받고, 디스크의 표기로 적는다.
#[test]
fn subfolders_can_be_excluded_and_included_again() {
    let e = Env::new();
    let proj = e.dir("proj");
    e.dir("proj/logs/deep");
    e.dir("proj/build/out");
    e.dir("proj/로그"); // 한글 이름. 자모를 풀어 쓴 표기로 넘겨도 디스크의 표기로 적어야 한다.
    let outside = e.dir("elsewhere");
    assert_eq!(e.run(&["folders", "add", s(&proj)]).0, 0);

    let (code, out, _) = e.run(&["folders", "exclude", s(&proj), "logs"]);
    assert_eq!((code, out.contains("제외했습니다: logs")), (0, true), "{out}");
    let (code, out, _) = e.run(&["folders", "exclude", s(&proj), s(&proj.join("build/out"))]);
    assert_eq!((code, out.contains("제외했습니다: build/out")), (0, true), "{out}");
    let decomposed = "\u{1105}\u{1169}\u{1100}\u{1173}"; // ‘로그’를 자모로 풀어 쓴 것
    let (code, out, _) = e.run(&["folders", "exclude", s(&proj), decomposed]);
    assert_eq!((code, out.contains("제외했습니다: 로그")), (0, true), "{out}");
    let (code, out, _) = e.run(&["folders", "exclude", s(&proj), "logs/"]);
    assert_eq!((code, out.contains("이미 제외한 폴더입니다")), (0, true), "{out}");

    let saved = fs::read_to_string(e.config()).unwrap();
    assert!(saved.contains("\"exclude\""), "{saved}");
    let (_, list, _) = e.run(&["folders"]);
    for rel in ["logs", "build/out", "로그"] {
        assert!(list.contains(&format!("    제외: {rel}\n")), "{list}");
    }

    // 받지 않는 것: 폴더 자신, 밖의 폴더, 없는 폴더, 등록하지 않은 폴더
    for bad in [s(&proj), s(&outside), "../elsewhere"] {
        let (code, _, err) = e.run(&["folders", "exclude", s(&proj), bad]);
        assert_eq!((code, err.contains("하위 폴더가 아닙니다")), (1, true), "{bad}: {err}");
    }
    let (code, _, err) = e.run(&["folders", "exclude", s(&proj), "missing"]);
    assert_eq!((code, err.contains("폴더를 찾을 수 없습니다")), (1, true), "{err}");
    let (code, _, err) = e.run(&["folders", "exclude", s(&outside), "x"]);
    assert_eq!((code, err.contains("등록되어 있지 않습니다")), (1, true), "{err}");
    assert_eq!(fs::read_to_string(e.config()).unwrap(), saved, "rejected commands do not touch the file");

    // 다시 포함. 디스크에서 없어진 폴더도 뺄 수 있다.
    fs::remove_dir_all(proj.join("logs")).unwrap();
    let (code, out, _) = e.run(&["folders", "include", s(&proj), "logs"]);
    assert_eq!((code, out.contains("다시 포함했습니다: logs")), (0, true), "{out}");
    let (code, _, err) = e.run(&["folders", "include", s(&proj), "logs"]);
    assert_eq!((code, err.contains("제외한 폴더가 아닙니다")), (1, true), "{err}");
    assert_eq!(e.run(&["folders", "include", s(&proj), "build/out"]).0, 0);
    assert_eq!(e.run(&["folders", "include", s(&proj), "로그"]).0, 0);
    assert!(!fs::read_to_string(e.config()).unwrap().contains("exclude"));
    assert_eq!(e.run(&["folders", "exclude", s(&proj)]).0, 2, "missing argument is a usage error");
}
