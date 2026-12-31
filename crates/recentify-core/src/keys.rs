//! 팝업 안에서 쓰는 키. 동작마다 기본 조합이 있고, 사용자가 바꾼 것만 설정 파일에 적는다.
//! 팝업을 부르는 전역 단축키는 [`crate::hotkey`]가 따로 다룬다.

use crate::hotkey::{Hotkey, Key};
use crate::lang::{pick, Lang};
use serde_json::{Map, Value};

/// 조합을 바꿀 수 있는 팝업 동작. 선언한 순서가 단축키 창에 보이는 순서다.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Action {
    Insert,
    Mark,
    MarkUp,
    Open,
    Reveal,
    CopyFile,
    CopyPath,
    Sort,
    Settings,
}

impl Action {
    pub const ALL: [Action; 9] = [
        Action::Insert,
        Action::Mark,
        Action::MarkUp,
        Action::Open,
        Action::Reveal,
        Action::CopyFile,
        Action::CopyPath,
        Action::Sort,
        Action::Settings,
    ];

    /// 설정 파일에 적는 이름.
    pub fn id(self) -> &'static str {
        match self {
            Action::Insert => "insert",
            Action::Mark => "mark",
            Action::MarkUp => "mark_up",
            Action::Open => "open",
            Action::Reveal => "reveal",
            Action::CopyFile => "copy_file",
            Action::CopyPath => "copy_path",
            Action::Sort => "sort",
            Action::Settings => "settings",
        }
    }

    pub fn from_id(id: &str) -> Option<Action> {
        Action::ALL.into_iter().find(|a| a.id() == id)
    }

    pub fn default_chord(self) -> Chord {
        match self {
            Action::Insert => Chord::plain(ChordKey::Return),
            Action::Mark => Chord::plain(ChordKey::Tab),
            Action::MarkUp => Chord { shift: true, ..Chord::plain(ChordKey::Tab) },
            Action::Open => Chord::cmd(ChordKey::Return),
            Action::Reveal => Chord::cmd(ChordKey::Char('r')),
            Action::CopyFile => Chord::cmd(ChordKey::Char('c')),
            Action::CopyPath => Chord { shift: true, ..Chord::cmd(ChordKey::Char('c')) },
            Action::Sort => Chord::cmd(ChordKey::Char('t')),
            Action::Settings => Chord::cmd(ChordKey::Char(',')),
        }
    }

    /// 단축키 창에 적는 동작 이름.
    pub fn title(self, lang: Lang) -> &'static str {
        match self {
            Action::Insert => pick(lang, "파일 넣기", "Insert file", "ファイルを挿入"),
            Action::Mark => pick(lang, "표시하고 아래로", "Mark and move down", "マークして下へ"),
            Action::MarkUp => pick(lang, "표시하고 위로", "Mark and move up", "マークして上へ"),
            Action::Open => pick(lang, "파일 열기", "Open file", "ファイルを開く"),
            Action::Reveal => pick(lang, "파일이 든 폴더 열기", "Show in Finder", "Finder で表示"),
            Action::CopyFile => pick(lang, "파일로 복사", "Copy as file", "ファイルとしてコピー"),
            Action::CopyPath => pick(lang, "경로를 글자로 복사", "Copy path as text", "パスをテキストでコピー"),
            Action::Sort => pick(lang, "정렬 기준 바꾸기", "Switch sort order", "並び順を切り替え"),
            Action::Settings => pick(lang, "설정 열기", "Open Settings", "設定を開く"),
        }
    }
}

/// 조합에 쓰는 글자 아닌 키들(글자와 숫자 말고 받는 문장 부호).
pub const PUNCTUATION: &str = ",./;'[]\\-=`";

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ChordKey {
    /// 소문자, 숫자, [`PUNCTUATION`]의 문장 부호.
    Char(char),
    Return,
    Tab,
}

/// 팝업 안에서 누르는 조합.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Chord {
    pub ctrl: bool,
    pub alt: bool,
    pub cmd: bool,
    pub shift: bool,
    pub key: ChordKey,
}

/// 조합을 쓸 수 없는 이유.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum KeyError {
    /// ⌘가 없다. ⌘ 없이 쓰는 것은 Return과 Tab(⇧ 가능)뿐이다.
    NeedsCommand,
    /// 팝업이 다른 일에 쓰는 고정 조합이다(⌘1~⌘9, ⌘A, ⌘X, ⌘V).
    Reserved,
    /// 팝업을 부르는 전역 단축키와 같다.
    Hotkey,
}

impl KeyError {
    pub fn message(self, lang: Lang) -> &'static str {
        match self {
            KeyError::NeedsCommand => pick(
                lang,
                "⌘와 함께 누르세요. ⌘ 없이 쓸 수 있는 키는 ↩와 tab뿐입니다(⇧는 붙일 수 있음).",
                "Hold ⌘ as well. Only ↩ and tab work without ⌘ (⇧ may be added).",
                "⌘ と一緒に押してください。⌘ なしで使えるのは ↩ と tab だけです（⇧ は付けられます）。",
            ),
            KeyError::Reserved => pick(
                lang,
                "⌘1~⌘9(그룹 바꾸기)와 ⌘A, ⌘X, ⌘V(검색어 편집)는 쓸 수 없습니다.",
                "⌘1–⌘9 (switch group) and ⌘A, ⌘X, ⌘V (editing the search) cannot be used.",
                "⌘1〜⌘9（グループ切り替え）と ⌘A、⌘X、⌘V（検索語の編集）は使えません。",
            ),
            KeyError::Hotkey => pick(
                lang,
                "팝업을 부르는 단축키와 같은 조합입니다.",
                "That is the hotkey that opens the popup.",
                "ポップアップを呼び出すショートカットと同じ組み合わせです。",
            ),
        }
    }
}

impl Chord {
    pub const fn plain(key: ChordKey) -> Chord {
        Chord { ctrl: false, alt: false, cmd: false, shift: false, key }
    }

    pub const fn cmd(key: ChordKey) -> Chord {
        Chord { ctrl: false, alt: false, cmd: true, shift: false, key }
    }

    /// 설정 파일 표기를 읽는다. 예: `cmd+shift+c`, `return`, `shift+tab`, `cmd+,`.
    pub fn parse(text: &str) -> Result<Chord, String> {
        let mut chord = Chord::plain(ChordKey::Return);
        let mut key = None;
        for part in text.trim().split('+').map(str::trim) {
            match part.to_lowercase().as_str() {
                "cmd" | "command" => chord.cmd = true,
                "shift" => chord.shift = true,
                "alt" | "opt" | "option" => chord.alt = true,
                "ctrl" | "control" => chord.ctrl = true,
                name => {
                    let parsed = match name {
                        "return" | "enter" => ChordKey::Return,
                        "tab" => ChordKey::Tab,
                        _ => {
                            let mut chars = name.chars();
                            match (chars.next(), chars.next()) {
                                (Some(c), None)
                                    if c.is_ascii_lowercase() || c.is_ascii_digit() || PUNCTUATION.contains(c) =>
                                {
                                    ChordKey::Char(c)
                                }
                                _ => return Err(format!("unknown key: {part}")),
                            }
                        }
                    };
                    if key.replace(parsed).is_some() {
                        return Err(format!("more than one key: {text}"));
                    }
                }
            }
        }
        chord.key = key.ok_or_else(|| format!("no key: {text}"))?;
        Ok(chord)
    }

    /// 설정 파일에 적는 표기. `parse`가 그대로 다시 읽는다.
    pub fn name(&self) -> String {
        let mut out = String::new();
        for (on, word) in [(self.ctrl, "ctrl+"), (self.alt, "alt+"), (self.cmd, "cmd+"), (self.shift, "shift+")] {
            if on {
                out.push_str(word);
            }
        }
        match self.key {
            ChordKey::Char(c) => out.push(c),
            ChordKey::Return => out.push_str("return"),
            ChordKey::Tab => out.push_str("tab"),
        }
        out
    }

    /// 화면에 보이는 표기. 예: `⌘⇧C`, `↩`, `⇧tab`. Tab은 화살표와 헷갈리지 않게 글자로 적는다.
    pub fn label(&self) -> String {
        let mut out = String::new();
        for (on, sign) in [(self.ctrl, '⌃'), (self.alt, '⌥'), (self.cmd, '⌘'), (self.shift, '⇧')] {
            if on {
                out.push(sign);
            }
        }
        match self.key {
            ChordKey::Char(c) => out.push(c.to_ascii_uppercase()),
            ChordKey::Return => out.push('↩'),
            ChordKey::Tab => out.push_str("tab"),
        }
        out
    }

    /// 팝업의 동작에 쓸 수 있는 모양인지. 다른 동작과 겹치는지는 [`Keymap::assign`]이 본다.
    pub fn usable(&self, hotkey: Option<&Hotkey>) -> Result<(), KeyError> {
        if !self.cmd {
            // ⌘ 없는 글자는 검색어로 들어가야 한다. ⌃와 ⌥ 조합은 검색 필드와 입력기가 쓴다.
            let bare = !self.ctrl && !self.alt && matches!(self.key, ChordKey::Return | ChordKey::Tab);
            if !bare {
                return Err(KeyError::NeedsCommand);
            }
        }
        if self.cmd && !self.shift && !self.alt && !self.ctrl {
            if let ChordKey::Char(c) = self.key {
                if ('1'..='9').contains(&c) || matches!(c, 'a' | 'x' | 'v') {
                    return Err(KeyError::Reserved);
                }
            }
        }
        if hotkey.is_some_and(|h| self.same_as(h)) {
            return Err(KeyError::Hotkey);
        }
        Ok(())
    }

    fn same_as(&self, h: &Hotkey) -> bool {
        let key = match (self.key, h.key) {
            (ChordKey::Char(a), Key::Char(b)) => a == b,
            (ChordKey::Tab, Key::Tab) => true,
            _ => false,
        };
        key && (self.ctrl, self.alt, self.cmd, self.shift) == (h.ctrl, h.alt, h.cmd, h.shift)
    }
}

/// 동작마다의 조합. 기본과 다른 것만 들고 있다.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct Keymap {
    custom: Vec<(Action, Chord)>,
}

impl Keymap {
    pub fn get(&self, action: Action) -> Chord {
        self.custom.iter().find(|(a, _)| *a == action).map_or_else(|| action.default_chord(), |(_, c)| *c)
    }

    /// 이 조합이 맡은 동작.
    pub fn action_for(&self, chord: &Chord) -> Option<Action> {
        Action::ALL.into_iter().find(|a| self.get(*a) == *chord)
    }

    /// 팝업을 부르는 전역 단축키로 쓰려는 조합을 이미 쓰고 있는 동작.
    pub fn action_for_hotkey(&self, hotkey: &Hotkey) -> Option<Action> {
        Action::ALL.into_iter().find(|a| self.get(*a).same_as(hotkey))
    }

    pub fn is_default(&self) -> bool {
        self.custom.is_empty()
    }

    pub fn reset(&mut self) {
        self.custom.clear();
    }

    fn put(&mut self, action: Action, chord: Chord) {
        self.custom.retain(|(a, _)| *a != action);
        if chord != action.default_chord() {
            self.custom.push((action, chord));
        }
        // 바꾼 순서와 상관없이 같은 설정은 같은 값이 되게 동작 순서로 둔다.
        self.custom.sort_by_key(|(a, _)| Action::ALL.iter().position(|x| x == a));
    }

    /// 동작의 조합을 바꾼다. 다른 동작이 쓰던 조합이면 둘을 맞바꾸고 그 동작을 돌려준다
    /// (맞바꾸지 않으면 ‘넣기’와 ‘열기’처럼 서로의 키를 원할 때 바꿀 길이 없다).
    pub fn assign(
        &mut self,
        action: Action,
        chord: Chord,
        hotkey: Option<&Hotkey>,
    ) -> Result<Option<Action>, KeyError> {
        chord.usable(hotkey)?;
        let old = self.get(action);
        let other = self.action_for(&chord).filter(|a| *a != action);
        if let Some(other) = other {
            self.put(other, old);
        }
        self.put(action, chord);
        Ok(other)
    }

    /// 설정 파일의 `keys` 항목. 기본과 같으면 None(적지 않는다).
    pub fn to_json(&self) -> Option<Value> {
        if self.custom.is_empty() {
            return None;
        }
        let mut map = Map::new();
        for action in Action::ALL {
            if let Some((_, chord)) = self.custom.iter().find(|(a, _)| *a == action) {
                map.insert(action.id().into(), Value::String(chord.name()));
            }
        }
        Some(Value::Object(map))
    }

    /// 설정 파일의 `keys` 항목을 읽는다. 모르는 동작, 쓸 수 없는 조합, 두 동작이 같은 조합이면 오류다.
    pub fn from_json(value: &Value) -> Result<Keymap, String> {
        let Value::Object(map) = value else { return Err(format!("keys: {value}")) };
        let mut keys = Keymap::default();
        for (id, v) in map {
            let action = Action::from_id(id).ok_or_else(|| format!("keys: unknown action {id}"))?;
            let Value::String(text) = v else { return Err(format!("keys.{id}: {v}")) };
            let chord = Chord::parse(text).map_err(|e| format!("keys.{id}: {e}"))?;
            chord.usable(None).map_err(|e| format!("keys.{id}: {}", e.message(Lang::En)))?;
            keys.put(action, chord);
        }
        for (n, a) in Action::ALL.into_iter().enumerate() {
            if let Some(b) = Action::ALL[n + 1..].iter().find(|b| keys.get(**b) == keys.get(a)) {
                return Err(format!("keys: {} and {} use the same key {}", a.id(), b.id(), keys.get(a).name()));
            }
        }
        Ok(keys)
    }
}
