//! 정렬 시각 표기. 문구는 화면 언어를 따른다.

use objc2_foundation::{NSCalendar, NSCalendarUnit, NSDate};
use recentify_core::lang::{current, pick, Lang};
use recentify_core::{Nanos, TimeSource};

const MONTHS: [&str; 12] = ["Jan", "Feb", "Mar", "Apr", "May", "Jun", "Jul", "Aug", "Sep", "Oct", "Nov", "Dec"];

/// 시각 뒤(영어와 일본어는 앞)에 그 시각이 추가인지 수정인지 붙인다.
pub fn with_source(base: &str, source: Option<TimeSource>) -> String {
    sourced(current(), base, source)
}

fn sourced(lang: Lang, base: &str, source: Option<TimeSource>) -> String {
    match (source, lang) {
        (Some(TimeSource::Added), Lang::Ko) => format!("{base} 추가"),
        (Some(TimeSource::Modified), Lang::Ko) => format!("{base} 수정"),
        (Some(TimeSource::Added), Lang::En) => format!("Added {base}"),
        (Some(TimeSource::Modified), Lang::En) => format!("Modified {base}"),
        (Some(TimeSource::Added), Lang::Ja) => format!("追加 {base}"),
        (Some(TimeSource::Modified), Lang::Ja) => format!("変更 {base}"),
        (None, _) => base.to_string(),
    }
}

/// 1분 안쪽과 1시간 안쪽의 표기. 달력이 필요 없는 부분이라 따로 두고 테스트한다.
fn recent(lang: Lang, secs: u64) -> Option<String> {
    if secs < 60 {
        return Some(pick(lang, "방금", "just now", "たった今").into());
    }
    if secs < 3600 {
        return Some(match lang {
            Lang::Ko => format!("{}분 전", secs / 60),
            Lang::En => format!("{}m ago", secs / 60),
            Lang::Ja => format!("{}分前", secs / 60),
        });
    }
    None
}

pub fn format(t: Option<Nanos>, now: Nanos) -> String {
    let lang = current();
    let Some(t) = t else { return pick(lang, "시각 없음", "no date", "日時なし").into() };
    let t = t.min(now);
    let secs = (now - t) / 1_000_000_000;
    if let Some(text) = recent(lang, secs as u64) {
        return text;
    }
    let cal = NSCalendar::currentCalendar();
    let units = NSCalendarUnit::Year
        | NSCalendarUnit::Month
        | NSCalendarUnit::Day
        | NSCalendarUnit::Hour
        | NSCalendarUnit::Minute;
    let date = NSDate::dateWithTimeIntervalSince1970(t as f64 / 1e9);
    let nowd = NSDate::dateWithTimeIntervalSince1970(now as f64 / 1e9);
    let c = cal.components_fromDate(units, &date);
    let n = cal.components_fromDate(units, &nowd);
    let hm = format!("{:02}:{:02}", c.hour(), c.minute());
    if cal.isDate_inSameDayAsDate(&date, &nowd) {
        return hm;
    }
    let yesterday = NSDate::dateWithTimeIntervalSince1970(now as f64 / 1e9 - 86_400.0);
    if cal.isDate_inSameDayAsDate(&date, &yesterday) {
        return match lang {
            Lang::Ko => format!("어제 {hm}"),
            Lang::En => format!("yesterday {hm}"),
            Lang::Ja => format!("昨日 {hm}"),
        };
    }
    let month = MONTHS.get((c.month() - 1).clamp(0, 11) as usize).copied().unwrap_or("");
    if c.year() == n.year() {
        return match lang {
            Lang::Ko => format!("{}월 {}일", c.month(), c.day()),
            Lang::En => format!("{month} {}", c.day()),
            Lang::Ja => format!("{}月{}日", c.month(), c.day()),
        };
    }
    match lang {
        Lang::Ko => format!("{}. {}. {}.", c.year(), c.month(), c.day()),
        Lang::En => format!("{month} {}, {}", c.day(), c.year()),
        Lang::Ja => format!("{}年{}月{}日", c.year(), c.month(), c.day()),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// 시각 표기의 문구는 화면 언어를 따른다.
    #[test]
    fn wording_follows_the_language() {
        assert_eq!(recent(Lang::Ko, 5).as_deref(), Some("방금"));
        assert_eq!(recent(Lang::En, 5).as_deref(), Some("just now"));
        assert_eq!(recent(Lang::Ko, 32 * 60).as_deref(), Some("32분 전"));
        assert_eq!(recent(Lang::En, 32 * 60).as_deref(), Some("32m ago"));
        assert_eq!(recent(Lang::En, 3600), None, "한 시간부터는 시각으로 적는다");
        assert_eq!(sourced(Lang::Ko, "32분 전", Some(TimeSource::Added)), "32분 전 추가");
        assert_eq!(sourced(Lang::En, "32m ago", Some(TimeSource::Added)), "Added 32m ago");
        assert_eq!(sourced(Lang::Ko, "13:20", Some(TimeSource::Modified)), "13:20 수정");
        assert_eq!(sourced(Lang::En, "13:20", Some(TimeSource::Modified)), "Modified 13:20");
        assert_eq!(sourced(Lang::En, "13:20", None), "13:20");
        assert_eq!(recent(Lang::Ja, 5).as_deref(), Some("たった今"));
        assert_eq!(recent(Lang::Ja, 32 * 60).as_deref(), Some("32分前"));
        assert_eq!(sourced(Lang::Ja, "32分前", Some(TimeSource::Added)), "追加 32分前");
        assert_eq!(sourced(Lang::Ja, "13:20", Some(TimeSource::Modified)), "変更 13:20");
    }
}
