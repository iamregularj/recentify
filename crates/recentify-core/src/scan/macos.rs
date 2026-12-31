//! macOS 열거. `getattrlistbulk(2)` 한 번에 여러 항목의 이름, 종류, 플래그, 파일 ID,
//! 수정 시각, 추가 시각을 받는다. 파일마다 stat을 따로 부르지 않는다.

use super::{base_prefix, Batch, Probe, ScanError};
use crate::entry::{Entry, Nanos};
use crate::filter;
use std::ffi::{c_char, c_int, c_void, CString};
use std::path::Path;

#[repr(C)]
#[derive(Default)]
struct AttrList {
    bitmapcount: u16,
    reserved: u16,
    commonattr: u32,
    volattr: u32,
    dirattr: u32,
    fileattr: u32,
    forkattr: u32,
}

const ATTR_BIT_MAP_COUNT: u16 = 5;
const ATTR_CMN_NAME: u32 = 0x0000_0001;
const ATTR_CMN_OBJTYPE: u32 = 0x0000_0008;
const ATTR_CMN_MODTIME: u32 = 0x0000_0400;
const ATTR_CMN_FLAGS: u32 = 0x0004_0000;
const ATTR_CMN_FILEID: u32 = 0x0200_0000;
const ATTR_CMN_ADDEDTIME: u32 = 0x1000_0000;
const ATTR_CMN_RETURNED_ATTRS: u32 = 0x8000_0000;
const FSOPT_NOFOLLOW: u64 = 0x0000_0001;
const FSOPT_PACK_INVAL_ATTRS: u64 = 0x0000_0008;
const O_RDONLY: c_int = 0x0000;
const O_DIRECTORY: c_int = 0x0010_0000;
const O_CLOEXEC: c_int = 0x0100_0000;
const VREG: u32 = 1;
const VDIR: u32 = 2;
const VLNK: u32 = 5;
const UF_HIDDEN: u32 = 0x0000_8000;
const BUF_SIZE: usize = 128 * 1024;

extern "C" {
    fn open(path: *const c_char, flags: c_int, ...) -> c_int;
    fn close(fd: c_int) -> c_int;
    fn getattrlistbulk(fd: c_int, list: *mut AttrList, buf: *mut c_void, size: usize, opts: u64) -> c_int;
    fn getattrlist(path: *const c_char, list: *mut AttrList, buf: *mut c_void, size: usize, opts: u64) -> c_int;
    fn __error() -> *mut c_int;
}

fn errno() -> i32 {
    unsafe { *__error() }
}

/// 항목 하나의 레이아웃. 속성은 비트 순서대로, 4바이트 경계에 붙어 나온다.
/// FSOPT_PACK_INVAL_ATTRS 덕분에 값이 없는 속성도 자리를 차지해 위치가 고정된다.
///   0 길이(u32) · 4 반환된 속성(attribute_set_t, 20) · 24 이름(attrreference_t, 8)
///  32 종류(u32) · 36 수정 시각(timespec, 16) · 52 플래그(u32) · 56 파일 ID(u64) · 64 추가 시각(timespec, 16)
mod off {
    pub const RETURNED: usize = 4;
    pub const NAME: usize = 24;
    pub const OBJTYPE: usize = 32;
    pub const MODTIME: usize = 36;
    pub const FLAGS: usize = 52;
    pub const FILEID: usize = 56;
    pub const ADDEDTIME: usize = 64;
    pub const END: usize = 80;
}

fn rd<T: Copy>(buf: &[u8], at: usize) -> T {
    assert!(at + std::mem::size_of::<T>() <= buf.len());
    unsafe { std::ptr::read_unaligned(buf.as_ptr().add(at) as *const T) }
}

fn timespec(buf: &[u8], at: usize) -> Nanos {
    let sec: i64 = rd(buf, at);
    let nsec: i64 = rd(buf, at + 8);
    sec.saturating_mul(1_000_000_000).saturating_add(nsec)
}

struct Fd(c_int);
impl Drop for Fd {
    fn drop(&mut self) {
        unsafe { close(self.0) };
    }
}

fn wanted() -> AttrList {
    AttrList {
        bitmapcount: ATTR_BIT_MAP_COUNT,
        commonattr: ATTR_CMN_RETURNED_ATTRS
            | ATTR_CMN_NAME
            | ATTR_CMN_OBJTYPE
            | ATTR_CMN_MODTIME
            | ATTR_CMN_FLAGS
            | ATTR_CMN_FILEID
            | ATTR_CMN_ADDEDTIME,
        ..Default::default()
    }
}

/// 경로 하나의 메타데이터를 읽는다. 심볼릭 링크는 따라가지 않는다. 열거와 같은 속성, 같은 규칙을 쓴다.
pub fn probe(path: &str, folder_index: usize) -> Probe {
    let Ok(c) = CString::new(path) else { return Probe::Skip };
    let Some(cut) = path.rfind('/') else { return Probe::Skip };
    let mut list = wanted();
    let mut buf = [0u8; 2048]; // 이름은 길어야 255자(UTF-8 765바이트)다
    let r = unsafe {
        getattrlist(
            c.as_ptr(),
            &mut list,
            buf.as_mut_ptr() as *mut c_void,
            buf.len(),
            FSOPT_NOFOLLOW | FSOPT_PACK_INVAL_ATTRS,
        )
    };
    if r != 0 {
        return match errno() {
            2 | 20 => Probe::Gone, // ENOENT, ENOTDIR
            _ => Probe::Skip,
        };
    }
    let len = rd::<u32>(&buf, 0) as usize;
    if len < off::END || len > buf.len() {
        return Probe::Skip;
    }
    let rec = &buf[..len];
    if rd::<u32>(rec, off::OBJTYPE) == VDIR {
        return Probe::Dir { hidden: rd::<u32>(rec, off::FLAGS) & UF_HIDDEN != 0 };
    }
    match parse(rec, &path[..=cut], folder_index, None, Nanos::MIN) {
        // 경로와 이름은 물어본 표기를 그대로 쓴다. 색인이 이 경로를 열쇠로 쓴다.
        Some(e) => Probe::File(Entry { path: path.to_string(), name: path[cut + 1..].to_string(), ..e }),
        None => Probe::Skip,
    }
}

pub fn scan_bulk(folder: &Path, folder_index: usize) -> Result<Vec<Entry>, ScanError> {
    let base = base_prefix(folder).ok_or(ScanError::Failed(-1))?;
    let mut out = Vec::new();
    read_dir(&base, folder_index, &mut Vec::new(), &mut out, None)?;
    Ok(out)
}

/// 디렉터리 하나를 읽어 후보 파일을 `files`에 더한다. `dirs`를 주면 들어갈 하위 폴더의 이름도 모은다.
/// `base`는 `/`로 끝나는 절대 경로다. `buf`는 호출 사이에 재사용하는 작업 공간이다.
pub fn read_dir(
    base: &str,
    folder_index: usize,
    buf: &mut Vec<u8>,
    out: &mut Vec<Entry>,
    dirs: Option<&mut Vec<String>>,
) -> Result<(), ScanError> {
    read_dir_batched(base, folder_index, buf, out, dirs, Nanos::MIN, None)
}

/// [`read_dir`]와 같지만, 커널에서 한 묶음(약 천 개)을 받을 때마다 `batch`를 부른다. `batch`가 `out`을 비우면
/// 파일이 수만 개인 디렉터리도 한꺼번에 메모리에 올리지 않는다. 최근 활동이 `newer_than`보다 이른 파일은
/// 항목을 만들지 않고 건너뛴다(캐시 표시 파일은 예외).
pub fn read_dir_batched(
    base: &str,
    folder_index: usize,
    buf: &mut Vec<u8>,
    out: &mut Vec<Entry>,
    mut dirs: Option<&mut Vec<String>>,
    newer_than: Nanos,
    mut batch: Option<Batch>,
) -> Result<(), ScanError> {
    let c = CString::new(base).map_err(|_| ScanError::Failed(-1))?;
    let fd = unsafe { open(c.as_ptr(), O_RDONLY | O_DIRECTORY | O_CLOEXEC) };
    if fd < 0 {
        return Err(ScanError::from_errno(errno()));
    }
    let fd = Fd(fd);

    let mut list = wanted();
    if buf.len() < BUF_SIZE {
        buf.resize(BUF_SIZE, 0);
    }
    loop {
        let n = unsafe {
            getattrlistbulk(fd.0, &mut list, buf.as_mut_ptr() as *mut c_void, buf.len(), FSOPT_PACK_INVAL_ATTRS)
        };
        if n < 0 {
            return Err(ScanError::from_errno(errno()));
        }
        if n == 0 {
            break;
        }
        let mut p = 0usize;
        for _ in 0..n {
            let len = rd::<u32>(buf, p) as usize;
            if len < off::END || p + len > buf.len() {
                return Err(ScanError::Failed(-2)); // 예상과 다른 레이아웃
            }
            if let Some(e) = parse(&buf[p..p + len], base, folder_index, dirs.as_deref_mut(), newer_than) {
                out.push(e);
            }
            p += len;
        }
        if let Some(batch) = batch.as_deref_mut() {
            batch(out);
        }
    }
    Ok(())
}

fn parse(
    rec: &[u8],
    base: &str,
    folder_index: usize,
    dirs: Option<&mut Vec<String>>,
    newer_than: Nanos,
) -> Option<Entry> {
    let returned: u32 = rd(rec, off::RETURNED);
    if returned & ATTR_CMN_NAME == 0 {
        return None;
    }
    let name_off: i32 = rd(rec, off::NAME);
    let name_len = rd::<u32>(rec, off::NAME + 4) as usize;
    let start = usize::try_from(off::NAME as isize + name_off as isize).ok()?;
    if name_len == 0 || start + name_len > rec.len() {
        return None;
    }
    // 끝의 NUL을 뺀다. UTF-8이 아닌 이름은 건너뛴다.
    let name = std::str::from_utf8(&rec[start..start + name_len - 1]).ok()?;

    let obj: u32 = rd(rec, off::OBJTYPE);
    let flags: u32 = rd(rec, off::FLAGS);
    if obj == VDIR {
        if let Some(dirs) = dirs {
            if filter::should_descend(name, flags & UF_HIDDEN != 0) {
                dirs.push(name.to_string());
            }
        }
        return None;
    }
    if !filter::is_candidate(name, obj == VREG, obj == VLNK, flags & UF_HIDDEN != 0) {
        return None;
    }
    let has = |bit: u32| returned & bit != 0;
    let added = has(ATTR_CMN_ADDEDTIME).then(|| timespec(rec, off::ADDEDTIME));
    let modified = has(ATTR_CMN_MODTIME).then(|| timespec(rec, off::MODTIME));
    if added.max(modified).unwrap_or(Nanos::MIN) < newer_than && name != filter::CACHE_TAG {
        return None;
    }
    Some(Entry {
        path: format!("{base}{name}"),
        name: name.to_string(),
        folder: folder_index,
        added,
        modified,
        file_id: has(ATTR_CMN_FILEID).then(|| rd(rec, off::FILEID)),
    })
}
