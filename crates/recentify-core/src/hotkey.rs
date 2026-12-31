//! 전역 단축키의 표기. 설정 파일에는 `cmd+e`처럼 적고 화면에는 `⌘E`로 보인다.
//! 키 코드로 바꾸는 일은 각 플랫폼 셸이 맡는다.

use crate::lang::tr;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Key {
    /// a–z, 0–9, `` ` ``. 소문자로 둔다.
    Char(char),
    Space,
    Tab,
    Escape,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Hotkey {
    pub ctrl: bool,
    pub alt: bool,
    pub cmd: bool,
    pub shift: bool,
    pub key: Key,
}

impl Default for Hotkey {
    /// ⌥R. 왼손만으로 누를 수 있다.
    fn default() -> Self {
        Hotkey { ctrl: false, alt: true, cmd: false, shift: false, key: Key::Char('r') }
    }
}

/// 여는 키로 쓸 수 없는 조합([`Hotkey::is_reserved`])을 골랐을 때의 안내. 설정 창과 명령줄이 같이 쓴다.
pub fn reserved_note() -> &'static str {
    crate::lang::tr(
        "⌘Q, ⌘W, ⌘V는 쓸 수 없습니다. 모든 앱에서 종료, 창 닫기, 붙여넣기를 가로채게 됩니다. 다른 조합을 고르세요.",
        "⌘Q, ⌘W and ⌘V cannot be used: they would take over quit, close and paste in every app. Choose another combination.",
        "⌘Q、⌘W、⌘V は使えません。すべてのアプリで終了、ウインドウを閉じる、ペーストを横取りしてしまいます。別の組み合わせを選んでください。",
    )
}

impl Hotkey {
    /// 팝업을 여는 키로 쓸 수 없는 조합. 전역 단축키는 모든 앱에서 그 키를 가로챈다. ⌘Q와 ⌘W를 가로채면
    /// 종료와 창 닫기가 막히고, ⌘V를 가로채면 붙여넣기가 막힌다(Recentify가 파일을 넣을 때 보내는 키이기도 하다).
    pub fn is_reserved(&self) -> bool {
        self.cmd && !self.alt && !self.ctrl && !self.shift && matches!(self.key, Key::Char('q' | 'w' | 'v'))
    }

    /// `cmd+e`, `cmd+shift+u`, `alt+space`, `⌘E` 같은 표기를 읽는다. 대소문자와 공백은 무시한다.
    /// 글자만 있거나 Shift만 붙은 조합은 평소 입력을 가로채므로 받지 않는다.
    pub fn parse(text: &str) -> Result<Hotkey, String> {
        let mut h = Hotkey { ctrl: false, alt: false, cmd: false, shift: false, key: Key::Space };
        let mut key = None;
        // ⌘E처럼 붙여 쓴 기호도 읽도록 기호 뒤에 구분자를 넣는다.
        let mut spaced = String::new();
        for c in text.trim().chars() {
            spaced.push(c);
            if matches!(c, '⌘' | '⇧' | '⌥' | '⌃') {
                spaced.push('+');
            }
        }
        for part in spaced.split(['+', '-', ' ']).filter(|p| !p.is_empty()) {
            let lower = part.to_lowercase();
            match lower.as_str() {
                "cmd" | "command" | "⌘" => h.cmd = true,
                "shift" | "⇧" => h.shift = true,
                "alt" | "opt" | "option" | "⌥" => h.alt = true,
                "ctrl" | "control" | "⌃" => h.ctrl = true,
                name => {
                    let parsed = match name {
                        "space" => Key::Space,
                        "tab" => Key::Tab,
                        "esc" | "escape" => Key::Escape,
                        _ => {
                            let mut chars = name.chars();
                            match (chars.next(), chars.next()) {
                                (Some(c), None) if c.is_ascii_lowercase() || c.is_ascii_digit() || c == '`' => {
                                    Key::Char(c)
                                }
                                _ => {
                                    return Err(format!(
                                        "{}: {part}",
                                        tr("모르는 키입니다", "unknown key", "不明なキーです")
                                    ))
                                }
                            }
                        }
                    };
                    if key.replace(parsed).is_some() {
                        return Err(tr("키는 하나만 적습니다", "give only one key", "キーは1つだけ指定します").into());
                    }
                }
            }
        }
        h.key = key.ok_or(tr(
            "키가 없습니다(예: cmd+e)",
            "no key given (example: cmd+e)",
            "キーがありません（例: cmd+e）",
        ))?;
        if !(h.cmd || h.alt || h.ctrl) {
            return Err(tr(
                "⌘, ⌥, ⌃ 가운데 하나는 있어야 합니다",
                "one of ⌘, ⌥, ⌃ is required",
                "⌘、⌥、⌃ のいずれかが必要です",
            )
            .into());
        }
        Ok(h)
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
            Key::Char(c) => out.push(c),
            Key::Space => out.push_str("space"),
            Key::Tab => out.push_str("tab"),
            Key::Escape => out.push_str("esc"),
        }
        out
    }

    /// 화면에 보이는 표기. 예: `⌘⇧U`, `⌥Space`.
    pub fn label(&self) -> String {
        let mut out = String::new();
        for (on, sign) in [(self.ctrl, '⌃'), (self.alt, '⌥'), (self.cmd, '⌘'), (self.shift, '⇧')] {
            if on {
                out.push(sign);
            }
        }
        match self.key {
            Key::Char(c) => out.push(c.to_ascii_uppercase()),
            Key::Space => out.push_str("Space"),
            Key::Tab => out.push_str("Tab"),
            Key::Escape => out.push_str("Esc"),
        }
        out
    }
}
