//! 설정 파일. 등록한 폴더와 기본 정렬 기준을 JSON 파일 하나에 둔다.
//!
//! ```json
//! { "version": 1,
//!   "sort": "activity",
//!   "menu_bar_icon": false,          (없으면 true)
//!   "language": "en",                (en, ko, ja 중 하나. 없으면 시스템 설정을 따름)
//!   "hotkey": "cmd+e",               (없으면 alt+r)
//!   "active_group": 2,               (마지막에 고른 폴더 그룹. 없으면 1)
//!   "folders": [ { "path": "/Users/me/Downloads" },
//!                { "path": "/Users/me/dev/project", "recursive": true, "group": 2 } ] }
//! ```
//!
//! 파일이 없으면 아직 설정한 적이 없는 것이다. 파일이 있고 폴더 목록이 비어 있으면
//! 사용자가 비운 것이므로 기본 폴더를 되살리지 않는다.

use crate::hotkey::Hotkey;
use crate::lang::{tr, Lang, Language};
use crate::order::SortKey;
use crate::registry;
use crate::scan::Folder;
use serde_json::{json, Map, Value};
use std::path::{Path, PathBuf};

pub const VERSION: u64 = 1;
/// 폴더 그룹의 최대 개수.
pub const MAX_GROUPS: u8 = 9;

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Config {
    pub folders: Vec<Folder>,
    pub sort: SortKey,
    /// 메뉴 막대에 아이콘을 둔다. 끄면 앱을 다시 실행할 때부터 숨긴다.
    pub menu_bar_icon: bool,
    /// 팝업을 부르는 전역 단축키. 설정 창에서 바꾸면 바로 적용하고, 파일이나 명령줄로 바꾸면 앱을 다시 실행할 때부터 적용한다.
    pub hotkey: Hotkey,
    /// 화면 문구의 언어. 기본은 시스템 설정을 따른다.
    pub language: Language,
    /// 팝업에서 마지막에 고른 폴더 그룹(1~9). 다음 호출도 이 그룹으로 연다.
    pub active_group: u8,
    /// 팝업 안에서 쓰는 키. 기본과 다른 것만 파일에 적는다.
    pub keys: crate::keys::Keymap,
    /// 이 버전이 모르는 최상위 항목. 다시 쓸 때 그대로 돌려놓는다.
    extra: Map<String, Value>,
}

impl Default for Config {
    fn default() -> Self {
        Config {
            folders: Vec::new(),
            sort: SortKey::default(),
            menu_bar_icon: true,
            hotkey: Hotkey::default(),
            language: Language::default(),
            active_group: 1,
            keys: crate::keys::Keymap::default(),
            extra: Map::new(),
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ConfigError {
    /// 읽거나 쓰지 못했다.
    Io(String),
    /// JSON이 아니거나 모양이 다르다.
    Invalid(String),
    /// 더 새로운 버전이 쓴 파일이다. 덮어쓰지 않는다.
    Newer(u64),
}

impl std::fmt::Display for ConfigError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            ConfigError::Io(e) => write!(f, "{e}"),
            ConfigError::Invalid(e) => {
                write!(
                    f,
                    "{}: {e}",
                    tr("형식이 올바르지 않습니다", "not in the expected format", "形式が正しくありません")
                )
            }
            ConfigError::Newer(v) => match crate::lang::current() {
                Lang::Ko => write!(f, "더 새로운 버전({v})의 설정 파일입니다"),
                Lang::En => write!(f, "the settings file is from a newer version ({v})"),
                Lang::Ja => write!(f, "より新しいバージョン({v})の設定ファイルです"),
            },
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Added {
    New,
    /// 이미 있던 폴더의 ‘하위 폴더 포함’만 바뀌었다.
    Updated,
    Unchanged,
}

pub fn sort_name(k: SortKey) -> &'static str {
    match k {
        SortKey::Activity => "activity",
        SortKey::Added => "added",
        SortKey::Modified => "modified",
    }
}

pub fn sort_from_name(s: &str) -> Option<SortKey> {
    match s {
        "activity" => Some(SortKey::Activity),
        "added" => Some(SortKey::Added),
        "modified" => Some(SortKey::Modified),
        _ => None,
    }
}

/// 설정 파일 위치. `RECENTIFY_CONFIG`가 있으면 그 경로를 쓴다(테스트용).
pub fn default_path() -> Option<PathBuf> {
    if let Some(p) = std::env::var_os("RECENTIFY_CONFIG").filter(|p| !p.is_empty()) {
        return Some(PathBuf::from(p));
    }
    let var = |k: &str| std::env::var_os(k).filter(|v| !v.is_empty()).map(PathBuf::from);
    if cfg!(target_os = "macos") {
        var("HOME").map(|h| h.join("Library/Application Support/Recentify/config.json"))
    } else if cfg!(windows) {
        var("APPDATA").map(|d| d.join("Recentify").join("config.json"))
    } else {
        var("XDG_CONFIG_HOME")
            .or_else(|| var("HOME").map(|h| h.join(".config")))
            .map(|d| d.join("recentify/config.json"))
    }
}

/// 처음 제안하는 폴더: 다운로드와 데스크톱.
pub fn initial(home: &Path) -> Config {
    Config {
        folders: vec![Folder::flat(home.join("Downloads")), Folder::flat(home.join("Desktop"))],
        ..Config::default()
    }
}

impl Config {
    pub fn parse(text: &str) -> Result<Config, ConfigError> {
        let root: Value = serde_json::from_str(text).map_err(|e| ConfigError::Invalid(e.to_string()))?;
        let Value::Object(mut map) = root else {
            return Err(ConfigError::Invalid(
                tr("최상위가 객체가 아닙니다", "the top level is not an object", "最上位がオブジェクトではありません")
                    .into(),
            ));
        };
        match map.remove("version") {
            Some(Value::Number(n)) if n.as_u64() == Some(VERSION) => {}
            Some(Value::Number(n)) if n.as_u64().is_some_and(|v| v > VERSION) => {
                return Err(ConfigError::Newer(n.as_u64().unwrap_or(0)))
            }
            None => {}
            Some(other) => return Err(ConfigError::Invalid(format!("version: {other}"))),
        }
        let sort = match map.remove("sort") {
            None => SortKey::default(),
            Some(Value::String(s)) => sort_from_name(&s).ok_or_else(|| ConfigError::Invalid(format!("sort: {s}")))?,
            Some(other) => return Err(ConfigError::Invalid(format!("sort: {other}"))),
        };
        let menu_bar_icon = match map.remove("menu_bar_icon") {
            None => true,
            Some(Value::Bool(b)) => b,
            Some(other) => return Err(ConfigError::Invalid(format!("menu_bar_icon: {other}"))),
        };
        let hotkey = match map.remove("hotkey") {
            None => Hotkey::default(),
            Some(Value::String(s)) => Hotkey::parse(&s).map_err(|e| ConfigError::Invalid(format!("hotkey: {e}")))?,
            Some(other) => return Err(ConfigError::Invalid(format!("hotkey: {other}"))),
        };
        let language = match map.remove("language") {
            None => Language::default(),
            Some(Value::String(s)) => {
                Language::from_name(&s).ok_or_else(|| ConfigError::Invalid(format!("language: {s}")))?
            }
            Some(other) => return Err(ConfigError::Invalid(format!("language: {other}"))),
        };
        let active_group = match map.remove("active_group") {
            None => 1,
            Some(v) => group_from(&v).ok_or_else(|| ConfigError::Invalid(format!("active_group: {v}")))?,
        };
        let mut folders = Vec::new();
        match map.remove("folders") {
            None => {}
            Some(Value::Array(items)) => {
                for item in items {
                    let Value::Object(f) = item else {
                        return Err(ConfigError::Invalid(
                            tr("folders 항목", "a folders entry", "folders の項目").into(),
                        ));
                    };
                    let Some(Value::String(path)) = f.get("path") else {
                        return Err(ConfigError::Invalid(
                            tr(
                                "folders 항목에 path가 없습니다",
                                "a folders entry has no path",
                                "folders の項目に path がありません",
                            )
                            .into(),
                        ));
                    };
                    if !Path::new(path).is_absolute() {
                        return Err(ConfigError::Invalid(format!(
                            "{}: {path}",
                            tr("절대 경로가 아닙니다", "not an absolute path", "絶対パスではありません")
                        )));
                    }
                    let recursive = match f.get("recursive") {
                        None => false,
                        Some(Value::Bool(b)) => *b,
                        Some(other) => return Err(ConfigError::Invalid(format!("recursive: {other}"))),
                    };
                    let group = match f.get("group") {
                        None => 1,
                        Some(v) => group_from(v).ok_or_else(|| ConfigError::Invalid(format!("group: {v}")))?,
                    };
                    let mut exclude: Vec<String> = Vec::new();
                    match f.get("exclude") {
                        None => {}
                        Some(Value::Array(items)) => {
                            for item in items {
                                let rel = item
                                    .as_str()
                                    .and_then(crate::filter::normalize_exclude)
                                    .ok_or_else(|| ConfigError::Invalid(format!("exclude: {item}")))?;
                                if !exclude.contains(&rel) {
                                    exclude.push(rel);
                                }
                            }
                        }
                        Some(other) => return Err(ConfigError::Invalid(format!("exclude: {other}"))),
                    }
                    folders.push(Folder { path: registry::normalize(Path::new(path)), recursive, group, exclude });
                }
            }
            Some(other) => return Err(ConfigError::Invalid(format!("folders: {other}"))),
        }
        let keys = match map.remove("keys") {
            None => crate::keys::Keymap::default(),
            Some(v) => crate::keys::Keymap::from_json(&v).map_err(ConfigError::Invalid)?,
        };
        Ok(Config { folders: distinct(folders), sort, menu_bar_icon, hotkey, language, active_group, keys, extra: map })
    }

    pub fn to_json(&self) -> String {
        let mut map = self.extra.clone();
        map.insert("version".into(), json!(VERSION));
        map.insert("sort".into(), json!(sort_name(self.sort)));
        if !self.menu_bar_icon {
            map.insert("menu_bar_icon".into(), json!(false));
        }
        if self.hotkey != Hotkey::default() {
            map.insert("hotkey".into(), json!(self.hotkey.name()));
        }
        if let Some(name) = self.language.name() {
            map.insert("language".into(), json!(name));
        }
        if self.active_group != 1 {
            map.insert("active_group".into(), json!(self.active_group));
        }
        if let Some(keys) = self.keys.to_json() {
            map.insert("keys".into(), keys);
        }
        let folders: Vec<Value> = self
            .folders
            .iter()
            .map(|f| {
                let mut entry = Map::new();
                entry.insert("path".into(), json!(f.path.to_string_lossy()));
                if f.recursive {
                    entry.insert("recursive".into(), json!(true));
                }
                if f.group != 1 {
                    entry.insert("group".into(), json!(f.group));
                }
                if !f.exclude.is_empty() {
                    entry.insert("exclude".into(), json!(f.exclude));
                }
                Value::Object(entry)
            })
            .collect();
        map.insert("folders".into(), Value::Array(folders));
        let mut text = serde_json::to_string_pretty(&Value::Object(map)).unwrap_or_default();
        text.push('\n');
        text
    }

    /// 폴더를 더한다. 같은 폴더가 이미 있으면 ‘하위 폴더 포함’만 맞춘다. 등록한 표기는 처음 것을 유지한다.
    pub fn add(&mut self, path: &Path, recursive: bool) -> Added {
        let path = registry::normalize(path);
        if let Some(existing) = self.folders.iter_mut().find(|f| registry::same_folder(&f.path, &path)) {
            if existing.recursive == recursive {
                return Added::Unchanged;
            }
            existing.recursive = recursive;
            return Added::Updated;
        }
        self.folders.push(Folder { path, recursive, group: 1, exclude: Vec::new() });
        Added::New
    }

    /// 폴더의 그룹을 바꾼다. 등록한 폴더가 아니거나 그룹이 1~9가 아니면 false.
    pub fn set_group(&mut self, path: &Path, group: u8) -> bool {
        if !(1..=MAX_GROUPS).contains(&group) {
            return false;
        }
        match self.folders.iter_mut().find(|f| registry::same_folder(&f.path, path)) {
            Some(f) => {
                f.group = group;
                true
            }
            None => false,
        }
    }

    /// 등록한 폴더의 하위 폴더 하나를 제외한다. `relative`는 그 폴더 기준 상대 경로.
    /// 등록한 폴더가 아니거나 경로가 올바르지 않으면 None, 이미 제외했으면 Some(false).
    pub fn exclude(&mut self, path: &Path, relative: &str) -> Option<bool> {
        let rel = crate::filter::normalize_exclude(relative)?;
        let f = self.folders.iter_mut().find(|f| registry::same_folder(&f.path, path))?;
        if f.exclude.contains(&rel) {
            return Some(false);
        }
        f.exclude.push(rel);
        f.exclude.sort();
        Some(true)
    }

    /// 제외했던 하위 폴더를 다시 포함한다. 뺀 것이 있으면 true.
    pub fn include(&mut self, path: &Path, relative: &str) -> bool {
        let Some(rel) = crate::filter::normalize_exclude(relative) else { return false };
        let Some(f) = self.folders.iter_mut().find(|f| registry::same_folder(&f.path, path)) else { return false };
        let before = f.exclude.len();
        f.exclude.retain(|x| *x != rel);
        f.exclude.len() != before
    }

    /// 폴더가 있는 그룹의 번호(작은 것부터).
    pub fn groups(&self) -> Vec<u8> {
        (1..=MAX_GROUPS).filter(|g| self.folders.iter().any(|f| f.group == *g)).collect()
    }

    /// 팝업이 열 그룹. 마지막에 고른 그룹에 폴더가 있으면 그 그룹, 없으면 폴더가 있는 가장 앞 그룹이다.
    pub fn shown_group(&self) -> u8 {
        let groups = self.groups();
        if groups.contains(&self.active_group) {
            self.active_group
        } else {
            groups.first().copied().unwrap_or(1)
        }
    }

    /// 한 그룹의 폴더(등록한 순서).
    pub fn folders_in(&self, group: u8) -> Vec<Folder> {
        self.folders.iter().filter(|f| f.group == group).cloned().collect()
    }

    /// 폴더를 뺀다. 디스크의 폴더는 건드리지 않는다. 뺀 것이 있으면 true.
    pub fn remove(&mut self, path: &Path) -> bool {
        let before = self.folders.len();
        self.folders.retain(|f| !registry::same_folder(&f.path, path));
        self.folders.len() != before
    }
}

/// 설정 파일의 그룹 값(1~9의 정수)을 읽는다.
fn group_from(v: &Value) -> Option<u8> {
    v.as_u64().filter(|g| (1..=MAX_GROUPS as u64).contains(g)).map(|g| g as u8)
}

/// 같은 디렉터리를 가리키는 항목은 처음 것만 남긴다.
fn distinct(folders: Vec<Folder>) -> Vec<Folder> {
    let firsts = registry::first_of_each(folders.iter().map(|f| f.path.as_path()));
    folders.into_iter().zip(firsts).filter(|(_, first)| *first).map(|(f, _)| f).collect()
}

/// 설정을 읽는다. 파일이 없으면 `Ok(None)`.
pub fn load(path: &Path) -> Result<Option<Config>, ConfigError> {
    match std::fs::read_to_string(path) {
        Ok(text) => Config::parse(&text).map(Some),
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(None),
        Err(e) => Err(ConfigError::Io(e.to_string())),
    }
}

/// 설정을 쓴다. 같은 폴더의 임시 파일에 쓴 뒤 이름을 바꿔, 쓰다 멈춰도 이전 파일이 남는다.
pub fn save(path: &Path, config: &Config) -> Result<(), ConfigError> {
    let io = |e: std::io::Error| ConfigError::Io(e.to_string());
    // 설정 파일을 다른 곳의 파일로 연결해 둔 경우(dotfiles 등) 링크를 일반 파일로 바꿔 버리지 않고, 연결된 파일을 바꾼다.
    let linked = std::fs::canonicalize(path).ok();
    let path = linked.as_deref().unwrap_or(path);
    let dir = path.parent().ok_or_else(|| {
        ConfigError::Io(
            tr(
                "설정 파일 위치가 올바르지 않습니다",
                "the settings file location is not valid",
                "設定ファイルの場所が正しくありません",
            )
            .into(),
        )
    })?;
    std::fs::create_dir_all(dir).map_err(io)?;
    let tmp = dir.join(format!(".config.json.{}.tmp", std::process::id()));
    std::fs::write(&tmp, config.to_json()).map_err(io)?;
    std::fs::rename(&tmp, path).map_err(|e| {
        let _ = std::fs::remove_file(&tmp);
        io(e)
    })
}
