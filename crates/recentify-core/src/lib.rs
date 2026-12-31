//! Recentify 코어. 플랫폼에 의존하지 않는 규칙(정렬, 필터, 검색, 경로 형식)과
//! 폴더 열거를 담는다. UI, 단축키, 입력 대상 처리는 각 플랫폼 셸이 맡는다.

pub mod config;
pub mod entry;
pub mod filter;
pub mod hotkey;
pub mod index;
pub mod insertion;
pub mod keys;
pub mod labels;
pub mod lang;
#[cfg(target_os = "macos")]
pub mod live;
pub mod order;
pub mod registry;
pub mod scan;
pub mod search;
#[cfg(target_os = "macos")]
pub mod watch;

pub use entry::{Entry, Nanos, TimeSource};
pub use order::SortKey;
pub use scan::{collect, collect_folders, collect_folders_with, Collected, Folder, ScanError, TreeLimits};
