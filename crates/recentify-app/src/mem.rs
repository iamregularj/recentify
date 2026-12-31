//! 이 프로세스가 지금 쓰는 메모리(메뉴의 버전 줄에 보인다).
//!
//! physical footprint를 읽는다. 활성 상태 보기의 ‘메모리’ 열이 보여 주는 수다.
//! Recentify는 프로세스가 하나라 이 값이 곧 합계다.

use recentify_core::lang::Lang;

/// `<libproc.h>`의 `rusage_info_v0`.
#[repr(C)]
#[derive(Default)]
struct RusageInfoV0 {
    uuid: [u8; 16],
    user_time: u64,
    system_time: u64,
    pkg_idle_wkups: u64,
    interrupt_wkups: u64,
    pageins: u64,
    wired_size: u64,
    resident_size: u64,
    phys_footprint: u64,
    proc_start_abstime: u64,
    proc_exit_abstime: u64,
}

const RUSAGE_INFO_V0: i32 = 0;

extern "C" {
    fn proc_pid_rusage(pid: i32, flavor: i32, buffer: *mut RusageInfoV0) -> i32;
}

/// physical footprint(바이트). 읽지 못하면 `None`이다. 0으로 대신하지 않는다.
pub fn footprint() -> Option<u64> {
    let mut info = RusageInfoV0::default();
    // SAFETY: 버퍼는 flavor 0이 채우는 구조체와 크기와 배치가 같고, 호출이 끝날 때까지 살아 있다.
    let status = unsafe { proc_pid_rusage(std::process::id() as i32, RUSAGE_INFO_V0, &mut info) };
    (status == 0 && info.phys_footprint > 0).then_some(info.phys_footprint)
}

/// 메뉴의 버전 줄. 메모리를 읽지 못했으면 버전만 적는다.
pub fn version_line(version: &str, bytes: Option<u64>, lang: Lang) -> String {
    let Some(bytes) = bytes else { return format!("Recentify {version}") };
    // 활성 상태 보기처럼 1024 × 1024 바이트를 1 MB로 적고 반올림한다.
    let mb = (bytes + 512 * 1024) / (1024 * 1024);
    let word = match lang {
        Lang::Ko => "현재 점유 메모리",
        Lang::En => "Memory in use:",
        Lang::Ja => "現在の使用メモリ",
    };
    format!("Recentify {version} · {word} {mb} MB")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn version_line_shows_memory_only_when_measured() {
        assert_eq!(version_line("0.1.0", None, Lang::Ko), "Recentify 0.1.0");
        assert_eq!(version_line("0.1.0", Some(38 * 1024 * 1024), Lang::Ko), "Recentify 0.1.0 · 현재 점유 메모리 38 MB");
        assert_eq!(version_line("0.1.0", Some(38 * 1024 * 1024), Lang::En), "Recentify 0.1.0 · Memory in use: 38 MB");
        assert_eq!(version_line("0.1.0", Some(38 * 1024 * 1024), Lang::Ja), "Recentify 0.1.0 · 現在の使用メモリ 38 MB");
        // 반올림: 38.4는 38, 38.5는 39.
        assert_eq!(
            version_line("1", Some(38 * 1024 * 1024 + 400 * 1024), Lang::En),
            "Recentify 1 · Memory in use: 38 MB"
        );
        assert_eq!(
            version_line("1", Some(38 * 1024 * 1024 + 512 * 1024), Lang::En),
            "Recentify 1 · Memory in use: 39 MB"
        );
    }

    /// 실행 중인 프로세스라면 값이 있고, 터무니없는 크기가 아니다.
    #[test]
    fn footprint_of_this_process_is_plausible() {
        let bytes = footprint().expect("footprint");
        assert!(bytes > 100 * 1024 && bytes < 4 * 1024 * 1024 * 1024, "{bytes}");
    }
}
