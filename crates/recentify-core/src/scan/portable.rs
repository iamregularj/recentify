//! 표준 라이브러리만 쓰는 열거. macOS가 아닌 플랫폼의 기본 구현이고,
//! macOS에서는 `getattrlistbulk` 구현과 결과를 비교하는 기준으로 쓴다.
//! 표준 라이브러리로는 ‘추가된 날짜’를 읽을 수 없어 `added`는 항상 None이다.

use super::{base_prefix, Batch, Probe, ScanError};
use crate::entry::{Entry, Nanos};
use crate::filter;
use std::path::Path;
use std::time::{SystemTime, UNIX_EPOCH};

fn nanos(t: SystemTime) -> Option<Nanos> {
    match t.duration_since(UNIX_EPOCH) {
        Ok(d) => Some(d.as_nanos() as Nanos),
        Err(e) => Some(-(e.duration().as_nanos() as Nanos)),
    }
}

pub fn scan_portable(folder: &Path, folder_index: usize) -> Result<Vec<Entry>, ScanError> {
    let base = base_prefix(folder).ok_or(ScanError::Failed(-1))?;
    let mut out = Vec::new();
    read_dir(&base, folder_index, &mut Vec::new(), &mut out, None)?;
    Ok(out)
}

/// 디렉터리 하나를 읽어 후보 파일을 `out`에 더한다. `dirs`를 주면 들어갈 하위 폴더의 이름도 모은다.
/// `_buf`는 macOS 구현과 모양을 맞추기 위한 인자이며 쓰지 않는다.
pub fn read_dir(
    base: &str,
    folder_index: usize,
    buf: &mut Vec<u8>,
    out: &mut Vec<Entry>,
    dirs: Option<&mut Vec<String>>,
) -> Result<(), ScanError> {
    read_dir_batched(base, folder_index, buf, out, dirs, Nanos::MIN, None)
}

/// 한 묶음으로 넘기는 파일 수.
const BATCH: usize = 1_024;

/// [`read_dir`]와 같지만, 파일이 [`BATCH`]개 모일 때마다와 끝에서 `batch`를 부른다.
/// 수정 시각이 `newer_than`보다 이른 파일은 건너뛴다(캐시 표시 파일은 예외).
pub fn read_dir_batched(
    base: &str,
    folder_index: usize,
    _buf: &mut Vec<u8>,
    out: &mut Vec<Entry>,
    mut dirs: Option<&mut Vec<String>>,
    newer_than: Nanos,
    mut batch: Option<Batch>,
) -> Result<(), ScanError> {
    let folder = Path::new(base);
    let meta = std::fs::metadata(folder).map_err(|e| ScanError::from_io(&e))?;
    if !meta.is_dir() {
        return Err(ScanError::NotADirectory);
    }
    let dir = std::fs::read_dir(folder).map_err(|e| ScanError::from_io(&e))?;
    for item in dir.flatten() {
        // UTF-8이 아닌 이름은 건너뛴다. 손실 변환한 경로를 넣으면 다른 파일을 가리킬 수 있다.
        let Ok(name) = item.file_name().into_string() else { continue };
        let Ok(ft) = item.file_type() else { continue };
        let Ok(md) = item.metadata() else { continue }; // 심볼릭 링크를 따라가지 않는다
        if ft.is_dir() {
            if let Some(dirs) = dirs.as_deref_mut() {
                if filter::should_descend(&name, is_hidden(&md)) {
                    dirs.push(name);
                }
            }
            continue;
        }
        if !filter::is_candidate(&name, ft.is_file(), ft.is_symlink(), is_hidden(&md)) {
            continue;
        }
        let modified = md.modified().ok().and_then(nanos);
        if modified.unwrap_or(Nanos::MIN) < newer_than && name != filter::CACHE_TAG {
            continue;
        }
        out.push(Entry {
            path: format!("{base}{name}"),
            name,
            folder: folder_index,
            added: None,
            modified,
            file_id: file_id(&md),
        });
        if out.len() >= BATCH {
            if let Some(batch) = batch.as_deref_mut() {
                batch(out);
            }
        }
    }
    if let Some(batch) = batch {
        batch(out);
    }
    Ok(())
}

/// 경로 하나의 메타데이터를 읽는다. 심볼릭 링크는 따라가지 않는다.
pub fn probe(path: &str, folder_index: usize) -> Probe {
    let Some(cut) = path.rfind('/') else { return Probe::Skip };
    let md = match std::fs::symlink_metadata(path) {
        Ok(md) => md,
        Err(e) => {
            return match ScanError::from_io(&e) {
                ScanError::NotFound | ScanError::NotADirectory => Probe::Gone,
                _ => Probe::Skip,
            }
        }
    };
    let ft = md.file_type();
    if ft.is_dir() {
        return Probe::Dir { hidden: is_hidden(&md) };
    }
    let name = &path[cut + 1..];
    if !filter::is_candidate(name, ft.is_file(), ft.is_symlink(), is_hidden(&md)) {
        return Probe::Skip;
    }
    Probe::File(Entry {
        path: path.to_string(),
        name: name.to_string(),
        folder: folder_index,
        added: None,
        modified: md.modified().ok().and_then(nanos),
        file_id: file_id(&md),
    })
}

#[cfg(target_os = "macos")]
fn is_hidden(md: &std::fs::Metadata) -> bool {
    use std::os::darwin::fs::MetadataExt;
    md.st_flags() & 0x8000 != 0 // UF_HIDDEN
}

#[cfg(windows)]
fn is_hidden(md: &std::fs::Metadata) -> bool {
    use std::os::windows::fs::MetadataExt;
    md.file_attributes() & 0x2 != 0 // FILE_ATTRIBUTE_HIDDEN
}

#[cfg(not(any(target_os = "macos", windows)))]
fn is_hidden(_md: &std::fs::Metadata) -> bool {
    false
}

#[cfg(unix)]
fn file_id(md: &std::fs::Metadata) -> Option<u64> {
    use std::os::unix::fs::MetadataExt;
    Some(md.ino())
}

#[cfg(not(unix))]
fn file_id(_md: &std::fs::Metadata) -> Option<u64> {
    None
}
