//! 명령줄. 인자 없이 실행하면 앱이 뜨고, 인자가 있으면 설정을 보거나 바꾸고 끝난다.
//! 종료 코드: 0 성공, 1 실패, 2 사용법 오류.

use crate::settings;
use recentify_core::config::{self, Added};
use recentify_core::hotkey::Hotkey;
use recentify_core::lang::{current, tr, Lang};
use recentify_core::scan::{scan, ScanError};
use std::path::Path;

const USAGE_KO: &str = "\
사용법:
  recentify                               앱을 실행합니다. 단축키(처음에는 ⌥R)로 호출합니다.
  recentify folders                       등록한 폴더를 보여 줍니다.
  recentify folders add <폴더> [--flat]   폴더를 등록합니다. 하위 폴더의 파일도 포함합니다.
                                          --flat을 붙이면 바로 아래 파일만 대상으로 합니다.
                                          --group N(1~9)으로 폴더 그룹을 정합니다. 팝업에서 ⌘1~⌘9로 그룹을 바꿉니다.
                                          이미 등록한 폴더면 하위 폴더 포함 여부만 바꿉니다.
  recentify folders remove <폴더>         등록을 해제합니다. 디스크의 폴더는 그대로 둡니다.
  recentify folders exclude <폴더> <하위 폴더>
                                          그 폴더 아래의 하위 폴더 하나를 목록에서 뺍니다. 그 아래의 파일도 모두 빠집니다.
  recentify folders include <폴더> <하위 폴더>
                                          뺐던 하위 폴더를 다시 넣습니다.
  recentify hotkey                        지금 단축키를 보여 줍니다.
  recentify hotkey <조합>                 단축키를 바꿉니다. 예: cmd+e, alt+space, cmd+shift+u
                                          ⌘(cmd), ⌥(alt), ⌃(ctrl) 가운데 하나와 글자·숫자·space·tab·esc.
                                          앱을 다시 실행하면 적용됩니다.
  recentify login                         로그인할 때 자동으로 시작하는지 보여 줍니다.
  recentify login on | off                로그인할 때 자동으로 시작하게 하거나 그만둡니다.
                                          앱 묶음(Recentify.app) 안의 실행 파일로 실행해야 합니다.
  recentify --version | --help
";

const USAGE_EN: &str = "\
Usage:
  recentify                               Start the app. Open the popup with the hotkey (⌥R at first).
  recentify folders                       List the watched folders.
  recentify folders add <folder> [--flat] Watch a folder, including files in its subfolders.
                                          With --flat, only files directly inside it.
                                          --group N (1-9) puts it in a folder group. Switch groups with ⌘1-⌘9 in the popup.
                                          For a folder already watched, this only changes the subfolder setting.
  recentify folders remove <folder>       Stop watching a folder. The folder on disk is left alone.
  recentify folders exclude <folder> <subfolder>
                                          Leave one subfolder of a watched folder, and everything under it, out of the list.
  recentify folders include <folder> <subfolder>
                                          Bring an excluded subfolder back.
  recentify hotkey                        Show the current hotkey.
  recentify hotkey <combination>          Change the hotkey. Examples: cmd+e, alt+space, cmd+shift+u
                                          One of ⌘ (cmd), ⌥ (alt), ⌃ (ctrl) plus a letter, digit, space, tab or esc.
                                          Takes effect when the app is restarted.
  recentify login                         Show whether Recentify starts at login.
  recentify login on | off                Start Recentify at login, or stop doing so.
                                          Run this from the executable inside Recentify.app.
  recentify --version | --help
";

const USAGE_JA: &str = "\
使い方:
  recentify                                 アプリを起動します。ショートカット（最初は ⌥R）で呼び出します。
  recentify folders                         監視フォルダを一覧表示します。
  recentify folders add <フォルダ> [--flat] フォルダを追加します。サブフォルダのファイルも含めます。
                                            --flat を付けると、直下のファイルのみを対象にします。
                                            --group N（1〜9）でフォルダグループを指定します。ポップアップで ⌘1〜⌘9 で切り替えます。
                                            追加済みのフォルダなら、サブフォルダを含めるかどうかだけを変更します。
  recentify folders remove <フォルダ>       監視を解除します。ディスク上のフォルダはそのままです。
  recentify folders exclude <フォルダ> <サブフォルダ>
                                            そのフォルダ内のサブフォルダを1つ、中のファイルごと一覧から外します。
  recentify folders include <フォルダ> <サブフォルダ>
                                            外したサブフォルダを元に戻します。
  recentify hotkey                          現在のショートカットを表示します。
  recentify hotkey <組み合わせ>             ショートカットを変更します。例: cmd+e, alt+space, cmd+shift+u
                                            ⌘(cmd)、⌥(alt)、⌃(ctrl) のいずれかと、文字・数字・space・tab・esc。
                                            アプリを再起動すると適用されます。
  recentify login                           ログイン時に自動で起動するかどうかを表示します。
  recentify login on | off                  ログイン時に自動で起動する、またはやめます。
                                            Recentify.app 内の実行ファイルから実行してください。
  recentify --version | --help
";

fn usage_text() -> &'static str {
    tr(USAGE_KO, USAGE_EN, USAGE_JA)
}

pub fn run(args: &[String]) -> i32 {
    let rest: Vec<&str> = args.iter().map(String::as_str).collect();
    match rest.as_slice() {
        ["--help" | "-h" | "help"] => {
            print!("{}", usage_text());
            0
        }
        ["--version" | "-V"] => {
            println!("recentify {}", env!("CARGO_PKG_VERSION"));
            0
        }
        ["folders"] | ["folders", "list"] => list(),
        ["folders", "add", tail @ ..] => {
            // 하위 폴더 포함이 기본이다. --recursive는 예전 표기라 받아 주기만 한다.
            // --group N을 먼저 떼어 낸다.
            let mut tail: Vec<&str> = tail.to_vec();
            let mut group = None;
            if let Some(at) = tail.iter().position(|a| *a == "--group") {
                match tail.get(at + 1).and_then(|n| n.parse::<u8>().ok()) {
                    Some(n) if (1..=config::MAX_GROUPS).contains(&n) => group = Some(n),
                    _ => return usage(),
                }
                tail.drain(at..=at + 1);
            }
            let is_option = |a: &str| matches!(a, "--flat" | "--recursive" | "-r");
            let flat = tail.contains(&"--flat");
            let paths: Vec<&&str> = tail.iter().filter(|a| !is_option(a)).collect();
            match paths.as_slice() {
                [path]
                    if !path.starts_with('-') && !(flat && tail.iter().any(|a| matches!(*a, "--recursive" | "-r"))) =>
                {
                    add(Path::new(path), !flat, group)
                }
                _ => usage(),
            }
        }
        ["folders", "remove", path] if !path.starts_with('-') => remove(Path::new(path)),
        ["folders", "exclude", path, sub] if !path.starts_with('-') && !sub.starts_with('-') => {
            exclude(Path::new(path), Path::new(sub), true)
        }
        ["folders", "include", path, sub] if !path.starts_with('-') && !sub.starts_with('-') => {
            exclude(Path::new(path), Path::new(sub), false)
        }
        ["hotkey"] => show_hotkey(),
        ["hotkey", combo] if !combo.starts_with('-') => set_hotkey(combo),
        ["login"] => login(None),
        ["login", "on"] => login(Some(true)),
        ["login", "off"] => login(Some(false)),
        _ => usage(),
    }
}

/// 로그인할 때 시작: 상태를 보여 주거나 바꾼다. 상태는 시스템의 로그인 항목에 있다(설정 파일이 아님).
#[cfg(target_os = "macos")]
fn login(change: Option<bool>) -> i32 {
    use crate::login::{self, Status};
    if login::status() == Status::Unavailable {
        return fail(tr(
            "앱 묶음(Recentify.app) 안의 실행 파일로 실행해야 로그인 항목을 정할 수 있습니다.",
            "Run this from the executable inside Recentify.app to manage the login item.",
            "ログイン項目を設定するには、Recentify.app 内の実行ファイルから実行してください。",
        ));
    }
    if let Some(on) = change {
        if let Err(e) = login::set(on) {
            return fail(e);
        }
    }
    println!(
        "{}",
        match login::status() {
            Status::On => tr("로그인할 때 시작합니다.", "Starts at login.", "ログイン時に起動します。"),
            Status::NeedsApproval => tr(
                "시스템 설정 › 일반 › 로그인 항목에서 Recentify를 켜야 시작합니다.",
                "Turn Recentify on in System Settings › General › Login Items to start at login.",
                "システム設定 › 一般 › ログイン項目で Recentify をオンにすると、ログイン時に起動します。",
            ),
            _ => tr("로그인할 때 시작하지 않습니다.", "Does not start at login.", "ログイン時に起動しません。"),
        }
    );
    0
}

#[cfg(not(target_os = "macos"))]
fn login(_change: Option<bool>) -> i32 {
    fail(tr(
        "이 플랫폼에서는 아직 지원하지 않습니다.",
        "Not supported on this platform yet.",
        "このプラットフォームではまだ対応していません。",
    ))
}

fn usage() -> i32 {
    eprint!("{}", usage_text());
    2
}

fn fail(message: impl std::fmt::Display) -> i32 {
    eprintln!("recentify: {message}");
    1
}

fn list() -> i32 {
    let loaded = settings::load();
    if let Some(e) = &loaded.error {
        return fail(e);
    }
    if !loaded.saved {
        println!(
            "{}",
            tr(
                "아직 저장한 설정이 없습니다. 아래는 처음 제안입니다.",
                "No settings saved yet. These are the suggested folders.",
                "保存された設定はまだありません。以下は初期の候補です。"
            )
        );
    }
    if loaded.config.folders.is_empty() {
        println!(
            "{}",
            tr(
                "등록한 폴더가 없습니다. recentify folders add <폴더>로 추가합니다.",
                "No watched folders. Add one with: recentify folders add <folder>",
                "監視フォルダがありません。recentify folders add <フォルダ> で追加します。"
            )
        );
    }
    let grouped = loaded.config.groups().len() > 1;
    for (i, f) in loaded.config.folders.iter().enumerate() {
        let state = match scan(&f.path, i) {
            Ok(_) => "",
            Err(ScanError::NotFound) => tr("  [폴더 없음]", "  [not found]", "  [フォルダなし]"),
            Err(ScanError::PermissionDenied) => tr("  [접근 권한 없음]", "  [no permission]", "  [アクセス権なし]"),
            Err(ScanError::NotADirectory) => tr("  [폴더가 아님]", "  [not a folder]", "  [フォルダではありません]"),
            Err(ScanError::Failed(_)) => tr("  [읽지 못함]", "  [unreadable]", "  [読み込めません]"),
        };
        let depth = if f.recursive {
            tr("  (하위 폴더 포함)", "  (with subfolders)", "  (サブフォルダを含む)")
        } else {
            ""
        };
        // 그룹을 나눴을 때만 그룹 번호를 앞에 적는다.
        let group = if grouped { format!("[{}] ", f.group) } else { String::new() };
        println!("{group}{}{depth}{state}", f.path.display());
        for x in &f.exclude {
            println!("    {} {x}", tr("제외:", "excluded:", "除外:"));
        }
    }
    0
}

/// 바꾸기 전의 설정. 저장한 적이 없으면 처음 제안에서 시작한다.
fn editable() -> Result<(std::path::PathBuf, config::Config), i32> {
    let Some(path) = config::default_path() else {
        return Err(fail(tr(
            "설정 파일 위치를 알 수 없습니다.",
            "The settings file location is unknown.",
            "設定ファイルの場所がわかりません。",
        )));
    };
    match config::load(&path) {
        Ok(Some(c)) => Ok((path, c)),
        Ok(None) => Ok((path, config::initial(&settings::home()))),
        // 읽지 못한 파일은 덮어쓰지 않는다.
        Err(e) => Err(fail(match current() {
            Lang::Ko => format!("설정 파일을 읽지 못해 바꾸지 않았습니다({e}). {}", path.display()),
            Lang::En => format!("Nothing changed: could not read the settings file ({e}). {}", path.display()),
            Lang::Ja => format!("設定ファイルを読み込めなかったため、変更していません({e})。{}", path.display()),
        })),
    }
}

fn add(path: &Path, recursive: bool, group: Option<u8>) -> i32 {
    match std::fs::metadata(path) {
        Ok(m) if m.is_dir() => {}
        Ok(_) => {
            return fail(format!(
                "{}: {}",
                tr("폴더가 아닙니다", "Not a folder", "フォルダではありません"),
                path.display()
            ))
        }
        Err(e) => return fail(format!("{}: {e}", path.display())),
    }
    let (file, mut c) = match editable() {
        Ok(v) => v,
        Err(code) => return code,
    };
    let outcome = c.add(path, recursive);
    let before = c.folders.clone();
    if let Some(g) = group {
        c.set_group(path, g);
    }
    if outcome != Added::Unchanged || c.folders != before || !file.exists() {
        if let Err(e) = config::save(&file, &c) {
            return fail(settings::unsaved(&e, &file));
        }
    }
    let shown = recentify_core::registry::normalize(path);
    let depth = if recursive {
        tr(" (하위 폴더 포함)", " (with subfolders)", " (サブフォルダを含む)")
    } else {
        ""
    };
    match outcome {
        Added::New => println!("{}: {}{depth}", tr("등록했습니다", "Now watching", "追加しました"), shown.display()),
        Added::Updated if recursive => {
            println!(
                "{}: {}",
                tr(
                    "하위 폴더를 포함하도록 바꿨습니다",
                    "Now including subfolders",
                    "サブフォルダを含めるように変更しました"
                ),
                shown.display()
            )
        }
        Added::Updated => {
            println!(
                "{}: {}",
                tr("바로 아래 파일만 보도록 바꿨습니다", "Now top level only", "直下のファイルのみに変更しました"),
                shown.display()
            )
        }
        Added::Unchanged => println!(
            "{}: {}{depth}",
            tr("이미 등록되어 있습니다", "Already watched", "すでに追加されています"),
            shown.display()
        ),
    }
    if let Some(g) = group {
        println!("{} {g}", tr("그룹", "Group", "グループ"));
    }
    0
}

fn remove(path: &Path) -> i32 {
    let (file, mut c) = match editable() {
        Ok(v) => v,
        Err(code) => return code,
    };
    if !c.remove(path) {
        return fail(format!(
            "{}: {}",
            tr("등록되어 있지 않습니다", "Not watched", "追加されていません"),
            path.display()
        ));
    }
    if let Err(e) = config::save(&file, &c) {
        return fail(settings::unsaved(&e, &file));
    }
    println!(
        "{}: {}",
        tr("등록을 해제했습니다", "No longer watching", "監視を解除しました"),
        recentify_core::registry::normalize(path).display()
    );
    0
}

/// 등록한 폴더의 하위 폴더 하나를 제외하거나(`on`), 다시 포함한다.
fn exclude(path: &Path, sub: &Path, on: bool) -> i32 {
    let (file, mut c) = match editable() {
        Ok(v) => v,
        Err(code) => return code,
    };
    let Some(folder) = c.folders.iter().find(|f| recentify_core::registry::same_folder(&f.path, path)).cloned() else {
        return fail(format!(
            "{}: {}",
            tr("등록되어 있지 않습니다", "Not watched", "追加されていません"),
            path.display()
        ));
    };
    let Some(rel) = recentify_core::registry::relative_under(&folder.path, sub) else {
        return fail(format!(
            "{}: {}",
            tr(
                "그 폴더 아래의 하위 폴더가 아닙니다",
                "Not a subfolder of that folder",
                "そのフォルダ内のサブフォルダではありません"
            ),
            sub.display()
        ));
    };
    if on {
        if !folder.path.join(&rel).is_dir() {
            return fail(format!(
                "{}: {}",
                tr("폴더를 찾을 수 없습니다", "Folder not found", "フォルダが見つかりません"),
                folder.path.join(&rel).display()
            ));
        }
        if c.exclude(&folder.path, &rel) != Some(true) {
            println!("{}: {rel}", tr("이미 제외한 폴더입니다", "Already excluded", "すでに除外されています"));
            return 0;
        }
    } else if !c.include(&folder.path, &rel) {
        return fail(format!("{}: {rel}", tr("제외한 폴더가 아닙니다", "Not excluded", "除外されていません")));
    }
    if let Err(e) = config::save(&file, &c) {
        return fail(settings::unsaved(&e, &file));
    }
    if on {
        println!("{}: {rel}", tr("제외했습니다", "Excluded", "除外しました"));
        if !folder.recursive {
            println!(
                "{}",
                tr(
                    "이 폴더는 ‘하위 폴더 포함’이 꺼져 있어 지금은 차이가 없습니다.",
                    "This folder is watched without subfolders, so it makes no difference for now.",
                    "このフォルダは「サブフォルダを含む」がオフのため、今は変化がありません。"
                )
            );
        }
    } else {
        println!("{}: {rel}", tr("다시 포함했습니다", "Included again", "再び含めました"));
    }
    0
}

fn show_hotkey() -> i32 {
    let loaded = settings::load();
    if let Some(e) = &loaded.error {
        return fail(e);
    }
    let h = loaded.config.hotkey;
    println!("{}  ({})", h.label(), h.name());
    0
}

fn set_hotkey(combo: &str) -> i32 {
    let hotkey = match Hotkey::parse(combo) {
        Ok(h) => h,
        Err(e) => {
            return fail(match current() {
                Lang::Ko => format!("단축키를 읽지 못했습니다({e}). 예: recentify hotkey cmd+e"),
                Lang::En => format!("Could not read the hotkey ({e}). Example: recentify hotkey cmd+e"),
                Lang::Ja => format!("ショートカットを読み取れませんでした({e})。例: recentify hotkey cmd+e"),
            })
        }
    };
    // 설정 창과 같은 규칙을 쓴다. 여기서 받아 주면 다음 실행부터 모든 앱에서 그 키를 가로챈다.
    if hotkey.is_reserved() {
        return fail(recentify_core::hotkey::reserved_note().to_string());
    }
    let (file, mut c) = match editable() {
        Ok(v) => v,
        Err(code) => return code,
    };
    if let Some(action) = c.keys.action_for_hotkey(&hotkey) {
        let (lang, key) = (current(), hotkey.label());
        let name = action.title(lang);
        return fail(match lang {
            Lang::Ko => format!("이 조합({key})은 팝업 안의 ‘{name}’에 쓰고 있습니다. 다른 조합을 고르세요."),
            Lang::En => format!("{key} is used inside the popup for “{name}”. Choose another combination."),
            Lang::Ja => format!("{key} はポップアップ内の「{name}」で使っています。別の組み合わせを選んでください。"),
        });
    }
    if c.hotkey == hotkey && file.exists() {
        match current() {
            Lang::Ko => println!("이미 {}입니다.", hotkey.label()),
            Lang::En => println!("The hotkey is already {}.", hotkey.label()),
            Lang::Ja => println!("すでに {} です。", hotkey.label()),
        }
        return 0;
    }
    c.hotkey = hotkey;
    if let Err(e) = config::save(&file, &c) {
        return fail(settings::unsaved(&e, &file));
    }
    match current() {
        Lang::Ko => println!("단축키를 {}로 바꿨습니다. 앱을 다시 실행하면 적용됩니다.", hotkey.label()),
        Lang::En => println!("Hotkey changed to {}. It takes effect when the app is restarted.", hotkey.label()),
        Lang::Ja => println!("ショートカットを {} に変更しました。アプリを再起動すると適用されます。", hotkey.label()),
    }
    0
}
