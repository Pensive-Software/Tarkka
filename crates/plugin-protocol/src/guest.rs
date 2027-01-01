//! The plugin's side of the calling convention: what [`export!`](crate::export) exports, and
//! [`call`] to ask Tarkka for something. The plugin SDK builds on these. A plugin can too, as the
//! one Tarkka's tests install does.

#![expect(
    unsafe_code,
    reason = "the calling convention hands buffers across the module's boundary as raw pointers"
)]

use std::{
    alloc::{Layout, alloc as allocate, dealloc, handle_alloc_error},
    sync::atomic::{AtomicU64, Ordering},
};

use crate::{Call, abi, calls, decode, encode, host};

/// Exports the calling convention from a plugin, with a `$handler`, a
/// [`calls::Handler`](crate::calls::Handler) made with `Default`, answering Tarkka's calls.
///
/// Tarkka makes every call from one thread, so the handler lives in that thread's local storage
/// and needn't be `Send`.
#[macro_export]
macro_rules! export {
    ($handler:ty) => {
        const _: () = {
            ::std::thread_local! {
                static HANDLER: ::core::cell::RefCell<$handler> =
                    ::core::cell::RefCell::new(<$handler as ::core::default::Default>::default());
            }

            #[unsafe(no_mangle)]
            extern "C" fn tarkka_protocol() -> u32 {
                $crate::VERSION
            }

            #[unsafe(no_mangle)]
            extern "C" fn tarkka_alloc(len: u32) -> u32 {
                $crate::guest::alloc(len)
            }

            /// # Safety
            ///
            /// Tarkka frees only a reply it was given.
            #[unsafe(no_mangle)]
            unsafe extern "C" fn tarkka_free(ptr: u32, len: u32) {
                unsafe { $crate::guest::free(ptr, len) }
            }

            /// # Safety
            ///
            /// Tarkka writes the request into bytes it got from `tarkka_alloc`.
            #[unsafe(no_mangle)]
            unsafe extern "C" fn tarkka_call(ptr: u32, len: u32) -> u64 {
                let request = unsafe { $crate::guest::take(ptr, len) };
                let reply =
                    HANDLER.with_borrow_mut(|handler| $crate::guest::answer(handler, &request));
                $crate::guest::give(reply)
            }
        };
    };
}

/// Answers the encoded `request` with `handler`. A request that isn't one panics, as Tarkka sent
/// it for another version of the protocol.
pub fn answer<H: calls::Handler + ?Sized>(handler: &mut H, request: &[u8]) -> Vec<u8> {
    let request: calls::Request = decode(request).expect("Tarkka's request is one of the calls");
    request.answer(handler)
}

/// Asks Tarkka for something, from any thread.
pub fn call<C: Call + Into<host::Request>>(call: C) -> C::Reply {
    let request = encode(&call.into());
    // SAFETY: Tarkka reads the request, and the reply it returns is the plugin's.
    let reply = unsafe {
        let packed = host_call(request.as_ptr() as u32, request.len() as u32);
        let (ptr, len) = abi::unpack(packed);
        take(ptr, len)
    };
    decode(&reply).expect("Tarkka's reply is the one for the call")
}

/// Writes `message` to Tarkka's log.
pub fn log(level: crate::LogLevel, message: impl Into<String>) {
    call(host::Log {
        level,
        message: message.into(),
    });
}

/// Every file under `folder`, such as `/workspace`, as paths relative to it, leaving out folders
/// named in `skip`, such as `.git`, wherever they are.
pub fn list_files(
    folder: impl Into<String>,
    skip: &[&str],
) -> Result<Vec<String>, crate::FileError> {
    call(host::ListFiles {
        folder: folder.into(),
        skip: skip.iter().map(|name| (*name).to_owned()).collect(),
    })
}

/// The bytes of each file at `paths`, such as `/workspace/src/main.rs`, in order.
pub fn read_files(paths: Vec<String>) -> Vec<Result<Vec<u8>, crate::FileError>> {
    call(host::ReadFiles { paths })
}

/// The bytes at each of `urls`, in order, for a plugin with the `network` permission.
pub fn download(urls: Vec<String>) -> Vec<Result<Vec<u8>, crate::DownloadError>> {
    call(host::Download { urls })
}

/// Runs the worktree's Gradle wrapper, for a plugin with the `build-tools` permission, as
/// [`host::RunGradle`] says.
pub fn run_gradle(
    files: Vec<crate::BuildFile>,
    args: Vec<String>,
    jdk: Option<String>,
) -> Result<(), crate::BuildError> {
    call(host::RunGradle { files, args, jdk })
}

/// Runs Maven on the worktree, for a plugin with the `build-tools` permission, as
/// [`host::RunMaven`] says.
pub fn run_maven(
    files: Vec<crate::BuildFile>,
    args: Vec<String>,
    jdk: Option<String>,
) -> Result<(), crate::BuildError> {
    call(host::RunMaven { files, args, jdk })
}

/// Shows `title` in Tarkka's title bar as work going on, such as indexing, until [`Progress`]
/// is dropped.
pub fn progress(title: impl Into<String>) -> Progress {
    let progress = Progress {
        id: next_id(),
        title: title.into(),
    };
    progress.report(None, None);
    progress
}

/// Work shown in Tarkka's title bar, which ends when it's dropped.
pub struct Progress {
    id: String,
    title: String,
}

impl Progress {
    /// Says how the work is going: `message` says more, such as what it's on, and `fraction`
    /// how far along it is, from 0 to 1, when that's known.
    pub fn report(&self, message: Option<String>, fraction: Option<f32>) {
        call(host::Progress {
            id: self.id.clone(),
            title: self.title.clone(),
            message,
            fraction,
        });
    }
}

impl Drop for Progress {
    fn drop(&mut self) {
        call(host::ProgressEnd {
            id: self.id.clone(),
        });
    }
}

/// Shows `item` in Tarkka's title bar, as [`host::SetTitleBarItem`] says, until what this returns
/// is dropped.
pub fn show_item(item: crate::TitleBarItem) -> ShownItem {
    let shown = ShownItem { id: next_id() };
    shown.set(item);
    shown
}

/// An item in Tarkka's title bar, which goes when this is dropped.
pub struct ShownItem {
    id: String,
}

impl ShownItem {
    /// What [`calls::ActOnTitleBarItem`] calls it.
    pub fn id(&self) -> &str {
        &self.id
    }

    /// Shows `item` in place of what it showed.
    pub fn set(&self, item: crate::TitleBarItem) {
        call(host::SetTitleBarItem {
            id: self.id.clone(),
            item,
        });
    }
}

impl Drop for ShownItem {
    fn drop(&mut self) {
        call(host::RemoveTitleBarItem {
            id: self.id.clone(),
        });
    }
}

/// `text` as a block of code in Markdown, on lines of its own, for quoting what a program said in a
/// [`TitleBarItem::description`](crate::TitleBarItem::description). Nothing in `text` can end the
/// block.
pub fn code_block(text: &str) -> String {
    let longest = (text.split(|c| c != '`')).map(str::len).max().unwrap_or(0);
    let fence = "`".repeat(longest.max(2) + 1);
    format!("\n{fence}\n{}\n{fence}\n", text.trim_end_matches('\n'))
}

/// An ID no other work or item made here has.
fn next_id() -> String {
    static NEXT: AtomicU64 = AtomicU64::new(0);
    NEXT.fetch_add(1, Ordering::Relaxed).to_string()
}

#[cfg(target_family = "wasm")]
#[link(wasm_import_module = "tarkka")]
unsafe extern "C" {
    #[link_name = "call"]
    fn host_call(ptr: u32, len: u32) -> u64;
}

/// Outside WebAssembly there's no Tarkka to call, but the module still builds, so a plugin's
/// other code can be tested natively.
#[cfg(not(target_family = "wasm"))]
unsafe fn host_call(_ptr: u32, _len: u32) -> u64 {
    panic!("only a plugin running in Tarkka can call Tarkka")
}

/// `len` bytes, which whoever is given them frees with [`free`] or owns with [`take`].
pub fn alloc(len: u32) -> u32 {
    if len == 0 {
        // No bytes need no allocation, just somewhere aligned.
        return 1;
    }
    let layout = layout(len);
    // SAFETY: the layout isn't empty.
    let ptr = unsafe { allocate(layout) };
    if ptr.is_null() {
        handle_alloc_error(layout);
    }
    ptr as u32
}

/// Frees bytes from [`alloc`] or [`give`].
///
/// # Safety
///
/// `ptr` and `len` must be bytes [`alloc`] or [`give`] returned, not yet freed or taken.
pub unsafe fn free(ptr: u32, len: u32) {
    if len > 0 {
        unsafe { dealloc(ptr as usize as *mut u8, layout(len)) };
    }
}

/// Owns bytes from [`alloc`], or a reply Tarkka wrote into them.
///
/// # Safety
///
/// As [`free`].
pub unsafe fn take(ptr: u32, len: u32) -> Vec<u8> {
    if len == 0 {
        return Vec::new();
    }
    // SAFETY: `alloc` allocated exactly `len` bytes of alignment 1 with the global allocator.
    unsafe { Vec::from_raw_parts(ptr as usize as *mut u8, len as usize, len as usize) }
}

/// Gives `bytes` to Tarkka, returning where they are, as `tarkka_call` does.
pub fn give(bytes: Vec<u8>) -> u64 {
    if bytes.is_empty() {
        return 0;
    }
    // Exactly as many bytes as there are, so `free` deallocates what was allocated.
    let bytes = bytes.into_boxed_slice();
    let len = bytes.len() as u32;
    let ptr = Box::into_raw(bytes) as *mut u8 as usize as u32;
    abi::pack(ptr, len)
}

fn layout(len: u32) -> Layout {
    Layout::from_size_align(len as usize, 1).expect("a u32 of bytes fits in memory")
}
