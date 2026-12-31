//! 설정 읽기. 팝업을 열 때마다 파일을 다시 읽어, 실행 중인 앱에도 바뀐 폴더가 바로 반영된다.
//! 파일을 지켜보는 상주 작업은 두지 않는다.

use recentify_core::config::{self, Config};
use recentify_core::lang::{current, tr, Lang};
use std::path::PathBuf;

pub struct Loaded {
    pub config: Config,
    /// 설정 파일을 읽지 못했을 때 사용자에게 보일 문구. 이때는 어떤 폴더도 조회하지 않는다.
    pub error: Option<String>,
    /// 설정 파일이 이미 있다. 없으면 `config`는 처음 제안(다운로드, 데스크톱)이다.
    pub saved: bool,
}

pub fn home() -> PathBuf {
    PathBuf::from(std::env::var_os("HOME").or_else(|| std::env::var_os("USERPROFILE")).unwrap_or_default())
}

pub fn load() -> Loaded {
    // RECENTIFY_FOLDERS(콜론 구분)는 테스트에서 합성 데이터 폴더를 지정할 때만 쓴다.
    // 경로 끝에 `/**`를 붙이면 하위 폴더를 포함한다.
    if let Ok(v) = std::env::var("RECENTIFY_FOLDERS") {
        let mut config = Config::default();
        for p in v.split(':').filter(|s| !s.is_empty()) {
            match p.strip_suffix("/**") {
                Some(tree) => config.add(std::path::Path::new(tree), true),
                None => config.add(std::path::Path::new(p), false),
            };
        }
        return Loaded { config, error: None, saved: false };
    }
    let Some(path) = config::default_path() else {
        return Loaded { config: Config::default(), error: Some(no_location().into()), saved: false };
    };
    match config::load(&path) {
        Ok(Some(config)) => Loaded { config, error: None, saved: true },
        Ok(None) => Loaded { config: config::initial(&home()), error: None, saved: false },
        Err(e) => Loaded { config: Config::default(), error: Some(unreadable(&e, &path)), saved: true },
    }
}

/// 설정을 고쳐 저장한다. 저장한 적이 없으면 처음 제안에서 시작한다. 읽지 못한 파일은 덮어쓰지 않는다.
#[cfg(target_os = "macos")]
pub fn edit(change: impl FnOnce(&mut Config)) -> Result<(), String> {
    if std::env::var_os("RECENTIFY_FOLDERS").is_some() {
        return Err(tr(
            "테스트용 폴더(RECENTIFY_FOLDERS)로 실행 중이라 설정을 저장하지 않습니다.",
            "Running with test folders (RECENTIFY_FOLDERS), so settings are not saved.",
            "テスト用フォルダ（RECENTIFY_FOLDERS）で実行中のため、設定を保存しません。",
        )
        .into());
    }
    let path = config::default_path().ok_or(no_location())?;
    let mut c = match config::load(&path) {
        Ok(Some(c)) => c,
        Ok(None) => config::initial(&home()),
        Err(e) => return Err(unreadable(&e, &path)),
    };
    change(&mut c);
    config::save(&path, &c).map_err(|e| unsaved(&e, &path))
}

fn no_location() -> &'static str {
    tr(
        "설정 파일 위치를 알 수 없습니다.",
        "The settings file location is unknown.",
        "設定ファイルの場所がわかりません。",
    )
}

/// 설정 파일을 읽지 못했을 때의 문구.
pub fn unreadable(e: &config::ConfigError, path: &std::path::Path) -> String {
    match current() {
        Lang::Ko => format!("설정 파일을 읽지 못했습니다({e}). {}", path.display()),
        Lang::En => format!("Could not read the settings file ({e}). {}", path.display()),
        Lang::Ja => format!("設定ファイルを読み込めませんでした({e})。{}", path.display()),
    }
}

/// 설정 파일을 쓰지 못했을 때의 문구.
pub fn unsaved(e: &config::ConfigError, path: &std::path::Path) -> String {
    match current() {
        Lang::Ko => format!("설정을 저장하지 못했습니다({e}). {}", path.display()),
        Lang::En => format!("Could not save the settings ({e}). {}", path.display()),
        Lang::Ja => format!("設定を保存できませんでした({e})。{}", path.display()),
    }
}
