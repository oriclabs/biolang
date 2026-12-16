//! Errors before memory runs out.
//!
//! Rust ends the process when an allocation fails, and with it the Python or
//! R session, or the app, that the engine runs in. So code that is about to
//! take a lot of memory asks for it here first ([`ensure`], [`ensure_matrix`],
//! [`ensure_file`]), and code that takes a little at a time, for as long as
//! there is input, calls [`check`], [`room`] or [`push`] as it goes. Each gives a
//! [`ErrorKind::MemoryError`], which a script can catch.
//!
//! Nothing here sets a limit of its own: what the system still has is the
//! limit, less a small reserve to report the error with.

use std::alloc::{GlobalAlloc, System};
use std::cell::Cell;
use std::sync::atomic::{AtomicU64, Ordering};

use crate::error::{BioLangError, ErrorKind, Result};
use crate::value::Value;

/// Kept free by the checks, to report the error and unwind with.
const RESERVE: u64 = 64 * 1024 * 1024;

/// Less than this is not worth asking about.
const SMALL: usize = 1024 * 1024;

/// How many calls of [`check`] pass between looks at the clock.
const CALLS: u32 = 16;

/// The least time between two looks at the system's memory.
#[cfg(not(target_arch = "wasm32"))]
const GAP: std::time::Duration = std::time::Duration::from_millis(10);

/// WebAssembly has no clock here, and looking is cheaper.
#[cfg(target_arch = "wasm32")]
const CALLS_PER_LOOK: u32 = 256;

/// A limit a host sets on the memory the engine may hold, in bytes; 0 is
/// none. A browser ends a tab long before WebAssembly's own 4 GB, and on
/// phones well under 1 GB, without the allocator ever failing, so there the
/// page says how much may be used ([`set_limit`]).
static LIMIT: AtomicU64 = AtomicU64::new(0);

/// Bytes held now, as counted by an allocator that calls [`note_taken`] and
/// [`note_given`] (bl-wasm's does). Native builds do not count.
static HELD: AtomicU64 = AtomicU64::new(0);

/// Sets the most memory the engine may hold, or none. The checks here then
/// fail with a MemoryError before it is reached, and an allocator that counts
/// refuses to go past it ([`within_limit`]).
pub fn set_limit(bytes: Option<u64>) {
    LIMIT.store(bytes.unwrap_or(0), Ordering::Relaxed);
}

/// The limit set with [`set_limit`].
pub fn limit() -> Option<u64> {
    match LIMIT.load(Ordering::Relaxed) {
        0 => None,
        bytes => Some(bytes),
    }
}

/// Bytes held now, where an allocator counts them.
pub fn held() -> u64 {
    HELD.load(Ordering::Relaxed)
}

/// For an allocator: `bytes` were given out.
#[inline]
pub fn note_taken(bytes: usize) {
    HELD.fetch_add(bytes as u64, Ordering::Relaxed);
}

/// For an allocator: `bytes` came back.
#[inline]
pub fn note_given(bytes: usize) {
    HELD.fetch_sub(bytes as u64, Ordering::Relaxed);
}

/// For an allocator: whether `bytes` more stay within the limit.
#[inline]
pub fn within_limit(bytes: usize) -> bool {
    limit().is_none_or(|limit| held().saturating_add(bytes as u64) <= limit)
}

thread_local! {
    static COUNT: Cell<u32> = const { Cell::new(0) };
    #[cfg(not(target_arch = "wasm32"))]
    static LOOKED: Cell<Option<std::time::Instant>> = const { Cell::new(None) };
}

/// Fails if `bytes` more cannot be had. `what` is what needs them, such as
/// "read_csv()".
pub fn ensure(bytes: usize, what: &str) -> Result<()> {
    if bytes < SMALL || has_room(bytes) {
        return Ok(());
    }
    Err(error(format!(
        "{what} needs about {}, more than the memory left{}",
        size(bytes as u64),
        left().map_or(String::new(), |left| format!(" ({})", size(left)))
    )))
}

/// Fails if a matrix of `rows` by `columns` numbers cannot be had; gives how
/// many numbers it holds.
pub fn ensure_matrix(rows: usize, columns: usize, what: &str) -> Result<usize> {
    let cells = rows.checked_mul(columns);
    let Some(bytes) = cells.and_then(|n| n.checked_mul(std::mem::size_of::<f64>())) else {
        return Err(error(format!(
            "{what}: a matrix of {rows} by {columns} is larger than any memory"
        )));
    };
    ensure(bytes, &format!("{what}: a matrix of {rows} by {columns}"))?;
    Ok(cells.unwrap_or_default())
}

/// Fails if the file at `path` does not fit in memory whole. A file that
/// cannot be looked at passes: reading it says what is wrong.
pub fn ensure_file(path: impl AsRef<std::path::Path>, what: &str) -> Result<()> {
    let Ok(meta) = std::fs::metadata(path.as_ref()) else {
        return Ok(());
    };
    let bytes = usize::try_from(meta.len()).unwrap_or(usize::MAX);
    ensure(
        bytes,
        &format!("{what} of the file '{}'", path.as_ref().display()),
    )
}

/// Fails when memory is nearly gone. For loops that take more with every
/// turn: it looks at the system's memory at most every 10 milliseconds, and
/// costs next to nothing in between.
#[inline]
pub fn check() -> Result<()> {
    let count = COUNT.with(|cell| {
        let count = cell.get().wrapping_add(1);
        cell.set(count);
        count
    });
    if count % CALLS == 0 {
        look(count)
    } else {
        Ok(())
    }
}

#[cfg(not(target_arch = "wasm32"))]
fn look(_count: u32) -> Result<()> {
    let now = std::time::Instant::now();
    let due = LOOKED.with(|cell| match cell.get() {
        Some(last) if now.duration_since(last) < GAP => false,
        _ => {
            cell.set(Some(now));
            true
        }
    });
    if due {
        nearly_gone()
    } else {
        Ok(())
    }
}

#[cfg(target_arch = "wasm32")]
fn look(count: u32) -> Result<()> {
    if count % CALLS_PER_LOOK == 0 {
        nearly_gone()
    } else {
        Ok(())
    }
}

#[cold]
fn nearly_gone() -> Result<()> {
    if has_room(0) {
        return Ok(());
    }
    Err(error("there is almost no memory left".to_string()))
}

/// Makes room for one more item in a list that may grow without end; for use
/// before each `push`. A list that cannot grow by half takes an eighth more,
/// so that it can use the memory there is.
#[inline]
pub fn room<T>(items: &mut Vec<T>, what: &str) -> Result<()> {
    check()?;
    if items.len() == items.capacity() {
        grow(items, 1, what)?;
    }
    Ok(())
}

/// An empty list with room for `count` items.
pub fn list<T>(count: usize) -> Result<Vec<T>> {
    let bytes = count.saturating_mul(std::mem::size_of::<T>());
    ensure(bytes, &format!("a list of {count} items"))?;
    Ok(Vec::with_capacity(count))
}

/// A copy of a list.
pub fn copy(items: &[Value]) -> Result<Vec<Value>> {
    let texts = items.iter().map(copy_size).sum::<usize>();
    let bytes = std::mem::size_of_val(items).saturating_add(texts);
    ensure(bytes, &format!("a copy of a list of {} items", items.len()))?;
    Ok(items.to_vec())
}

/// A list of everything an iterator gives.
pub fn collect<T>(items: impl Iterator<Item = T>, what: &str) -> Result<Vec<T>> {
    let mut all = Vec::new();
    for item in items {
        push(&mut all, item, what)?;
    }
    Ok(all)
}

/// Makes room for `more` items in a list.
#[inline]
pub fn room_for<T>(items: &mut Vec<T>, more: usize, what: &str) -> Result<()> {
    if items.capacity() - items.len() < more {
        grow(items, more, what)?;
    }
    Ok(())
}

/// At least how much memory a copy of `value` takes, as a host's own value
/// or as text.
pub fn copy_size(value: &Value) -> usize {
    const NUMBER: usize = std::mem::size_of::<f64>();
    let all = |items: &[Value]| items.iter().map(copy_size).sum::<usize>();
    match value {
        Value::Str(text) => text.len(),
        Value::DNA(seq) | Value::RNA(seq) | Value::Protein(seq) => seq.data.len(),
        Value::List(items) => all(items),
        Value::Tuple(items) | Value::Set(items) => all(items),
        Value::Record(fields) | Value::Map(fields) => fields.values().map(copy_size).sum(),
        Value::Table(table) => table.rows.iter().map(|row| all(row)).sum(),
        Value::Matrix(matrix) => matrix.data.len() * NUMBER,
        _ => NUMBER,
    }
}

/// [`room`], and the item added.
#[inline]
pub fn push<T>(items: &mut Vec<T>, item: T, what: &str) -> Result<()> {
    room(items, what)?;
    items.push(item);
    Ok(())
}

#[cold]
fn grow<T>(items: &mut Vec<T>, least: usize, what: &str) -> Result<()> {
    let each = std::mem::size_of::<T>().max(1);
    let half = (items.len() / 2).max(least).max(4);
    // Growing may hold the old list and the new one at once.
    let room = |more: usize| {
        let bytes = items.len().saturating_add(more).saturating_mul(each);
        bytes < SMALL || has_room(bytes)
    };
    let more = if room(half) {
        half
    } else {
        (items.len() / 8).max(least)
    };
    // Another program can take the memory between the look and the request, so
    // the request may still fail.
    if room(more) && bio_core::starved::may_fail(|| items.try_reserve_exact(more)).is_ok() {
        return Ok(());
    }
    Err(error(format!(
        "{what} has {} items, and there is no memory for more",
        items.len()
    )))
}

fn error(message: String) -> BioLangError {
    BioLangError::runtime(ErrorKind::MemoryError, message, None)
}

/// Whether `bytes`, and the reserve, can be had now.
fn has_room(bytes: usize) -> bool {
    if left().is_some_and(|left| left < (bytes as u64).saturating_add(reserve())) {
        return false;
    }
    let layout = bytes
        .checked_add(reserve() as usize)
        .and_then(|all| std::alloc::Layout::array::<u8>(all).ok());
    let Some(layout) = layout else {
        return false;
    };
    // Asking for it and giving it back is the one test that is right on
    // Windows and in WebAssembly, and for a limit set on the process. Memory
    // not written to costs the system nothing, so this is quick. It goes to
    // the system's allocator, as the program's own may not return when there
    // is no memory (see bl-embed), and `black_box` keeps the compiler from
    // leaving it out.
    // SAFETY: the layout is not empty, and the memory is given back as it
    // came, unused.
    // It is asked also where the system says what is left: that does not count
    // a limit on the process (`ulimit -v`, which batch systems set). With other
    // threads at work it takes about 6 microseconds on Linux, and as no page is
    // touched, the other threads are not disturbed.
    unsafe {
        let probe = std::hint::black_box(System.alloc(layout));
        if probe.is_null() {
            return false;
        }
        System.dealloc(probe, layout);
    }
    true
}

fn size(bytes: u64) -> String {
    const MB: u64 = 1_000_000;
    if bytes >= 1000 * MB {
        format!("{:.1} GB", bytes as f64 / 1e9)
    } else {
        format!("{} MB", bytes.div_ceil(MB))
    }
}

/// On a small system, a sixteenth of its memory.
fn reserve() -> u64 {
    total().map_or(RESERVE, |total| RESERVE.min(total / 16).max(1))
}

// Linux and macOS promise more memory than there is, and stop the process
// when it is used, so there the system has to be asked.

/// Memory that can still be used, where the system says.
#[cfg(any(target_os = "linux", target_os = "android"))]
fn left() -> Option<u64> {
    let system = linux::system_left();
    match (system, linux::group_left()) {
        (Some(a), Some(b)) => Some(a.min(b)),
        (a, b) => a.or(b),
    }
}

#[cfg(any(target_os = "linux", target_os = "android"))]
fn total() -> Option<u64> {
    static TOTAL: std::sync::OnceLock<Option<u64>> = std::sync::OnceLock::new();
    *TOTAL.get_or_init(|| {
        let system = linux::system_total();
        match (system, linux::group_limit()) {
            (Some(a), Some(b)) => Some(a.min(b)),
            (a, b) => a.or(b),
        }
    })
}

#[cfg(any(target_os = "linux", target_os = "android"))]
mod linux {
    use std::fs::read_to_string;
    use std::path::{Path, PathBuf};
    use std::sync::OnceLock;

    /// A line such as `MemAvailable:  123 kB`, in bytes.
    pub(super) fn field(text: &str, name: &str) -> Option<u64> {
        text.lines()
            .find_map(|line| line.strip_prefix(name)?.strip_prefix(':'))?
            .split_whitespace()
            .next()?
            .parse::<u64>()
            .ok()
            .map(|kb| kb * 1024)
    }

    pub fn system_left() -> Option<u64> {
        let text = read_to_string("/proc/meminfo").ok()?;
        Some(field(&text, "MemAvailable")? + field(&text, "SwapFree").unwrap_or(0))
    }

    pub fn system_total() -> Option<u64> {
        field(&read_to_string("/proc/meminfo").ok()?, "MemTotal")
    }

    /// The limits a container or a batch system (Docker, Slurm) sets: the
    /// folders of this process's control group and those above it that have
    /// one, with the names of their files.
    fn groups() -> &'static [Group] {
        static GROUPS: OnceLock<Vec<Group>> = OnceLock::new();
        GROUPS.get_or_init(|| {
            let of = read_to_string("/proc/self/cgroup").unwrap_or_default();
            let mut found = Vec::new();
            for line in of.lines() {
                let mut parts = line.splitn(3, ':');
                let (_, controllers, path) = (parts.next(), parts.next(), parts.next());
                let (Some(controllers), Some(path)) = (controllers, path) else {
                    continue;
                };
                let (root, names) = if controllers.is_empty() {
                    ("/sys/fs/cgroup", &VERSION_2)
                } else if controllers.split(',').any(|c| c == "memory") {
                    ("/sys/fs/cgroup/memory", &VERSION_1)
                } else {
                    continue;
                };
                let root = Path::new(root);
                let mut folder = root.join(path.trim_start_matches('/'));
                loop {
                    let group = Group {
                        folder: folder.clone(),
                        names,
                    };
                    if group.limit().is_some() {
                        found.push(group);
                    }
                    if folder == root || !folder.pop() || !folder.starts_with(root) {
                        break;
                    }
                }
            }
            found
        })
    }

    struct Names {
        limit: &'static str,
        used: &'static str,
        /// Files the system keeps in memory count as used, and go when the
        /// memory is needed.
        files: [&'static str; 2],
    }

    static VERSION_2: Names = Names {
        limit: "memory.max",
        used: "memory.current",
        files: ["inactive_file", "active_file"],
    };

    static VERSION_1: Names = Names {
        limit: "memory.limit_in_bytes",
        used: "memory.usage_in_bytes",
        files: ["total_inactive_file", "total_active_file"],
    };

    struct Group {
        folder: PathBuf,
        names: &'static Names,
    }

    impl Group {
        fn number(&self, file: &str) -> Option<u64> {
            read_to_string(self.folder.join(file))
                .ok()?
                .trim()
                .parse()
                .ok()
        }

        /// `None` for "max", and for version 1's word for it, a number
        /// beyond any memory.
        fn limit(&self) -> Option<u64> {
            self.number(self.names.limit).filter(|n| *n < 1 << 60)
        }

        fn left(&self) -> Option<u64> {
            let used = self.number(self.names.used)?;
            let stat = read_to_string(self.folder.join("memory.stat")).unwrap_or_default();
            let files: u64 = stat
                .lines()
                .filter_map(|line| line.split_once(' '))
                .filter(|(name, _)| self.names.files.contains(name))
                .filter_map(|(_, bytes)| bytes.trim().parse::<u64>().ok())
                .sum();
            Some(self.limit()?.saturating_sub(used.saturating_sub(files)))
        }
    }

    pub fn group_limit() -> Option<u64> {
        groups().iter().filter_map(Group::limit).min()
    }

    pub fn group_left() -> Option<u64> {
        groups().iter().filter_map(Group::left).min()
    }
}

/// macOS grows its swap as it needs to, so there is no number for what is
/// left; it says when memory is critically short. One request for more than
/// the whole of its memory is refused.
#[cfg(target_os = "macos")]
fn left() -> Option<u64> {
    match apple::number("kern.memorystatus_vm_pressure_level") {
        Some(4) => Some(0),
        _ => total().map(|all| all.saturating_add(reserve())),
    }
}

#[cfg(target_os = "macos")]
fn total() -> Option<u64> {
    apple::number("hw.memsize")
}

#[cfg(target_os = "macos")]
mod apple {
    use std::ffi::{c_char, c_int, c_void, CString};

    extern "C" {
        fn sysctlbyname(
            name: *const c_char,
            old: *mut c_void,
            old_size: *mut usize,
            new: *mut c_void,
            new_size: usize,
        ) -> c_int;
    }

    pub fn number(name: &str) -> Option<u64> {
        let name = CString::new(name).ok()?;
        let mut bytes = [0u8; 8];
        let mut size = bytes.len();
        // SAFETY: the name ends in a NUL, and the system writes at most
        // `size` bytes into `bytes`.
        let failed = unsafe {
            sysctlbyname(
                name.as_ptr(),
                bytes.as_mut_ptr().cast(),
                &mut size,
                std::ptr::null_mut(),
                0,
            )
        };
        // Apple's processors keep the low byte first, so a 4-byte number
        // reads the same from 8.
        (failed == 0).then(|| u64::from_le_bytes(bytes))
    }
}

/// iOS ends an app that uses more than its share, and says how much is left.
#[cfg(target_os = "ios")]
fn left() -> Option<u64> {
    extern "C" {
        fn os_proc_available_memory() -> usize;
    }
    // SAFETY: it takes nothing and only reads a count. 0 means there is no
    // limit to speak of (the simulator).
    match unsafe { os_proc_available_memory() } {
        0 => None,
        bytes => Some(bytes as u64),
    }
}

/// On Windows asking for the memory is enough.
#[cfg(not(any(
    target_os = "linux",
    target_os = "android",
    target_os = "macos",
    target_os = "ios",
    target_arch = "wasm32"
)))]
fn left() -> Option<u64> {
    None
}

#[cfg(not(any(
    target_os = "linux",
    target_os = "android",
    target_os = "macos",
    target_arch = "wasm32"
)))]
fn total() -> Option<u64> {
    None
}

/// In WebAssembly asking is enough too, unless the page set a limit: then
/// what is left is the limit less what the allocator counts as held.
#[cfg(target_arch = "wasm32")]
fn left() -> Option<u64> {
    limit().map(|limit| limit.saturating_sub(held()))
}

#[cfg(target_arch = "wasm32")]
fn total() -> Option<u64> {
    limit()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn what_fits_passes_and_what_cannot_is_an_error() {
        ensure(10 * SMALL, "test()").unwrap();
        for bytes in [usize::MAX, isize::MAX as usize, 1 << (usize::BITS - 3)] {
            let error = ensure(bytes, "test()").unwrap_err();
            assert_eq!(error.kind, ErrorKind::MemoryError);
            assert!(error.message.starts_with("test() needs about"), "{error}");
        }
    }

    #[test]
    fn a_matrix_whose_size_overflows_is_an_error() {
        assert_eq!(ensure_matrix(1000, 20, "zeros()").unwrap(), 20_000);
        assert_eq!(ensure_matrix(0, usize::MAX, "zeros()").unwrap(), 0);
        for side in [usize::MAX, 1 << (usize::BITS / 2)] {
            let error = ensure_matrix(side, side, "zeros()").unwrap_err();
            assert_eq!(error.kind, ErrorKind::MemoryError);
        }
    }

    #[test]
    fn a_list_grows_as_a_vec_does() {
        let mut items = Vec::new();
        for i in 0..100_000 {
            push(&mut items, i, "test()").unwrap();
        }
        assert_eq!(items.len(), 100_000);
        assert_eq!(items[99_999], 99_999);
        check().unwrap();
    }

    #[cfg(target_os = "linux")]
    #[test]
    fn linux_says_how_much_is_left() {
        let text = "MemTotal:       100 kB\nMemAvailable:    40 kB\n";
        assert_eq!(linux::field(text, "MemAvailable"), Some(40 * 1024));
        assert_eq!(linux::field(text, "SwapFree"), None);
        let (left, total) = (linux::system_left().unwrap(), total().unwrap());
        assert!(left > 0 && total > 0);
    }
}
