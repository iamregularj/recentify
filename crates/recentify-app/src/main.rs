//! Recentify macOS 앱. 단축키를 받는 상주 프로세스이며 Dock 아이콘이 없다.

#[cfg(target_os = "macos")]
mod draw;
#[cfg(target_os = "macos")]
mod hotkey;
#[cfg(target_os = "macos")]
mod indexer;
#[cfg(target_os = "macos")]
mod keyswin;
#[cfg(target_os = "macos")]
mod login;
#[cfg(target_os = "macos")]
mod mem;
#[cfg(target_os = "macos")]
mod menubar;
#[cfg(target_os = "macos")]
mod open;
#[cfg(target_os = "macos")]
mod paste;
#[cfg(target_os = "macos")]
mod popup;
#[cfg(target_os = "macos")]
mod prefs;
#[cfg(target_os = "macos")]
mod thumb;
#[cfg(target_os = "macos")]
mod timefmt;

mod cli;
mod locale;
mod settings;

/// 메인 스레드에서 ms 밀리초 뒤에 실행한다.
#[cfg(target_os = "macos")]
pub fn after_ms(ms: u64, f: Box<dyn FnOnce() + Send>) {
    let when = dispatch2::DispatchTime::NOW.time(ms as i64 * 1_000_000);
    let _ = dispatch2::DispatchQueue::main().after(when, f);
}

#[cfg(target_os = "macos")]
pub fn on_hotkey() {
    // Carbon 단축키 이벤트는 메인 스레드의 이벤트 루프에서 온다.
    if let Some(mtm) = objc2::MainThreadMarker::new() {
        if popup::is_open() {
            popup::close(); // 닫을 때는 설정을 읽을 일이 없다
            return;
        }
        // 설정 파일이나 명령줄로 바꾼 언어도 다음에 열 때부터 따른다.
        let loaded = settings::load();
        locale::apply(loaded.config.language);
        popup::toggle(mtm, loaded);
    }
}

fn main() {
    // 설정을 읽다가 나는 오류 문구도 맞는 언어로 나오게, 먼저 시스템 언어로 정해 두고 설정의 언어를 적용한다.
    locale::apply(recentify_core::lang::Language::System);
    let config = settings::load().config;
    locale::apply(config.language);
    let args: Vec<String> = std::env::args().skip(1).collect();
    if !args.is_empty() {
        std::process::exit(cli::run(&args));
    }
    run_app(config);
}

#[cfg(target_os = "macos")]
fn run_app(config: recentify_core::config::Config) {
    use objc2_app_kit::{NSApplication, NSApplicationActivationPolicy};
    use recentify_core::lang::{self, Lang};
    let mtm = objc2::MainThreadMarker::new().expect("main thread");
    let app = NSApplication::sharedApplication(mtm);
    app.setActivationPolicy(NSApplicationActivationPolicy::Accessory);
    // 설정의 단축키를 등록한다. 설정 창에서 바꾸면 바로 다시 등록하고, 설정 파일이나 명령줄로 바꾸면 다음 실행부터 적용된다.
    let key = config.hotkey;
    // 등록하지 못해도 끝내지 않는다. 안내를 띄우고 설정 창에서 다른 조합을 고르게 한다.
    let failed = hotkey::start(key, on_hotkey).err();
    if let Some(e) = failed {
        let (title, detail) = prefs::bind_failure(key, e, lang::current());
        eprintln!("recentify: {title} {detail}");
    }
    // 메뉴 막대 아이콘. 설정에서 껐거나 테스트용 폴더로 실행하면 올리지 않는다.
    if std::env::var_os("RECENTIFY_FOLDERS").is_none() && config.menu_bar_icon {
        menubar::install(mtm);
    }
    indexer::warm(config.folders);
    match (failed, lang::current()) {
        (Some(e), _) => after_ms(
            200,
            Box::new(move || {
                if let Some(mtm) = objc2::MainThreadMarker::new() {
                    prefs::report_bind_failure(mtm, key, e);
                }
            }),
        ),
        (None, Lang::Ko) => eprintln!("recentify: {}로 호출합니다.", key.label()),
        (None, Lang::En) => eprintln!("recentify: press {} to open.", key.label()),
        (None, Lang::Ja) => eprintln!("recentify: {} で呼び出します。", key.label()),
    }
    // 처음 실행: 손쉬운 사용 권한이 없으면 macOS의 요청 창을 바로 띄운다. 한 번만 하고,
    // 그 뒤에는 ↩로 넣으려 할 때와 설정의 단추에서 요청한다. 시험용 환경 변수로 실행할 때는 하지 않는다.
    let testing = [
        "RECENTIFY_FOLDERS",
        "RECENTIFY_CONFIG",
        "RECENTIFY_PREVIEW",
        "RECENTIFY_PREVIEW_SETTINGS",
        "RECENTIFY_PREVIEW_KEYS",
    ]
    .iter()
    .any(|k| std::env::var_os(k).is_some());
    if !testing {
        after_ms(600, Box::new(paste::request_access_once));
    }
    // 화면 확인용: 시작하자마자 설정 창을 띄운다. 값이 key면 실제로 열 때처럼 포커스를 가져오고, 아니면 가져오지 않는다.
    if let Some(mode) = std::env::var_os("RECENTIFY_PREVIEW_SETTINGS") {
        let activate = mode == "key";
        // 값이 png=<파일>이면 창의 내용을 그림으로 내보내고 끝낸다(화면을 찍을 수 없는 환경에서 배치를 볼 때).
        let png = mode.to_str().and_then(|m| m.strip_prefix("png=")).map(str::to_string);
        after_ms(
            200,
            Box::new(move || {
                if let Some(mtm) = objc2::MainThreadMarker::new() {
                    prefs::show(mtm, activate);
                    if let Some(out) = png {
                        after_ms(600, Box::new(move || std::process::exit(if prefs::snapshot(&out) { 0 } else { 1 })));
                    }
                }
            }),
        );
    }
    // 화면 확인용: 시작하자마자 단축키 창을 띄운다(포커스는 가져오지 않는다). 값은 쉼표로 나눈 단계다
    // (`set:<동작>=<조합>`, `reset`, `png=<파일>`: 창의 내용을 그림으로 내보내고 끝냄).
    if let Ok(steps) = std::env::var("RECENTIFY_PREVIEW_KEYS") {
        after_ms(
            200,
            Box::new(move || {
                if let Some(mtm) = objc2::MainThreadMarker::new() {
                    keyswin::show(mtm, false);
                    keyswin::preview(&steps);
                    if let Some(out) = steps.split(',').find_map(|s| s.trim().strip_prefix("png=")) {
                        let out = out.to_string();
                        after_ms(
                            600,
                            Box::new(move || std::process::exit(if keyswin::snapshot(&out) { 0 } else { 1 })),
                        );
                    }
                }
            }),
        );
    }
    // 화면 확인용: 시작하자마자 팝업을 띄운다(포커스는 가져오지 않는다).
    // `cycle=<N>`이 있으면 닫고 열기를 N번 되풀이한 뒤 닫힌 채로 남는다(여러 번 쓴 뒤의 대기 메모리를 잴 때).
    // `wait=<ms>`는 처음 띄우기 전에 기다리는 시간이다(색인이 준비된 뒤에 띄우려면 늘린다).
    if let Ok(steps) = std::env::var("RECENTIFY_PREVIEW") {
        let cycles = steps.split(',').find_map(|s| s.trim().strip_prefix("cycle=")?.parse::<u64>().ok()).unwrap_or(0);
        let wait = steps.split(',').find_map(|s| s.trim().strip_prefix("wait=")?.parse::<u64>().ok()).unwrap_or(200);
        // 한 번은 열기만 하고(기존 동작), cycle이 있으면 열고 닫기를 짝지어 닫힌 채로 끝낸다.
        for i in 0..(cycles * 2).max(1) {
            after_ms(wait + i * 1500, Box::new(on_hotkey));
        }
    }
    app.run();
}

#[cfg(not(target_os = "macos"))]
fn run_app(_config: recentify_core::config::Config) {
    eprintln!(
        "recentify: {}",
        recentify_core::lang::tr(
            "이 플랫폼의 앱은 아직 없습니다.",
            "there is no app for this platform yet.",
            "このプラットフォーム用のアプリはまだありません。"
        )
    );
    std::process::exit(1);
}
