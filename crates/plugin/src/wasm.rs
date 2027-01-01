//! Runs a plugin's WebAssembly module in a plugin host process, calling it through the calling
//! convention in the `plugin-protocol` crate.
//!
//! A module gets only the folders a [`Sandbox`] lends it. It has no environment variables,
//! standard input or network, and what it prints goes to standard error.
//!
//! A module that imports a shared memory can start threads. Each is another instance of the
//! module on a thread of its own, sharing the memory, with WASI files of its own lending the same
//! folders.
//!
//! Nothing here interrupts a plugin: the process it runs in is killed instead. Wasmtime's way of
//! interrupting, epoch checks at every loop and call, made a large plugin about 1.5 times slower.

#![expect(
    unsafe_code,
    reason = "Wasmtime can only load a compiled module unsafely, and a plugin's memory is read through raw pointers"
)]

use std::{
    fs,
    num::NonZeroUsize,
    ops::Range,
    path::{Path, PathBuf},
    sync::{
        Arc, OnceLock,
        atomic::{AtomicI32, AtomicUsize, Ordering},
    },
    thread,
};

use anyhow::{Context as _, Result, anyhow, bail};
use plugin_protocol::{abi, host};
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use wasmtime::{
    AsContext, AsContextMut, Caller, Config, Engine, Extern, ExternType, InstancePre, Linker,
    Memory, Module, SharedMemory, Store, TypedFunc,
};
use wasmtime_wasi::{FsPerms, WasiCtx, p1::WasiP1Ctx};

use crate::files::Folders;

/// The stack a plugin's thread runs on. Analysis can recurse deeply, as when inferring nested
/// generic types, so it's far larger than a thread's usual 2 MiB.
pub(crate) const THREAD_STACK: usize = 64 << 20;
/// How deep the plugin's own calls can go, which must fit in [`THREAD_STACK`] with room for the
/// host's calls.
const WASM_STACK: usize = 32 << 20;
/// The most a plugin reads or writes of a file in one WASI call. WASI's default of 64 KiB makes
/// reading a large file, such as a jar, many calls.
const MAX_IO: NonZeroUsize = NonZeroUsize::new(16 << 20).unwrap();

/// What a module can reach.
#[derive(Clone, Debug, Default, Serialize, Deserialize)]
pub struct Sandbox {
    pub mounts: Vec<Mount>,
}

/// A folder on this machine that a module sees at another path.
#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct Mount {
    pub host: PathBuf,
    /// Where the module sees it, such as `/workspace`.
    pub guest: String,
    /// Whether the module can change what's in it, rather than only read it.
    pub writable: bool,
}

/// Answers a request a plugin makes of Tarkka, encoded, from any of its threads.
pub(crate) type HostCalls = Arc<dyn Fn(Vec<u8>) -> Result<Vec<u8>> + Send + Sync>;
/// Called when one of the plugin's own threads fails, with why.
pub(crate) type Failed = Arc<dyn Fn(String) + Send + Sync>;

/// The instance a plugin is called through, on the thread that made it.
pub(crate) struct Instance {
    store: Store<Guest>,
    memory: GuestMemory,
    alloc: TypedFunc<u32, u32>,
    free: TypedFunc<(u32, u32), ()>,
    call: TypedFunc<(u32, u32), u64>,
}

/// What each of a plugin's stores holds: one for each thread.
struct Guest {
    wasi: WasiP1Ctx,
    plugin: Arc<Running>,
}

/// What every thread of a running plugin shares.
struct Running {
    sandbox: Sandbox,
    /// The folders `sandbox` lends, for the calls that read many files at once.
    folders: Folders,
    host_calls: HostCalls,
    failed: Failed,
    /// Set before anything in the plugin runs.
    pre: OnceLock<InstancePre<Guest>>,
    engine: Engine,
    /// Threads it started that are still running.
    threads: AtomicUsize,
    next_thread: AtomicI32,
    /// The most threads it can have started at once.
    max_threads: usize,
}

/// Compiles `module`, or loads it from `cache` when it was compiled before, and instantiates it
/// on this thread, which calls it after.
pub(crate) fn instantiate(
    module: &Path,
    cache: Option<&Path>,
    sandbox: Sandbox,
    host_calls: HostCalls,
    failed: Failed,
) -> Result<Instance> {
    let mut config = Config::new();
    config
        .max_wasm_stack(WASM_STACK)
        // WASI's async support is compiled in, and checks the stack against this, though nothing
        // here runs async.
        .async_stack_size(WASM_STACK + (2 << 20))
        .wasm_threads(true)
        .shared_memory(true);
    let engine = Engine::new(&config).map_err(anyhow::Error::from)?;
    let module = compile(&engine, module, cache)?;
    let mut linker = Linker::new(&engine);
    wasmtime_wasi::p1::add_to_linker_sync(&mut linker, |guest: &mut Guest| &mut guest.wasi)?;
    linker.func_wrap(abi::IMPORT_MODULE, abi::HOST_CALL, host_call)?;
    linker.func_wrap(
        "wasi",
        "thread-spawn",
        |caller: Caller<'_, Guest>, start: i32| caller.data().plugin.clone().spawn(start),
    )?;
    let cores = thread::available_parallelism().map_or(1, NonZeroUsize::get);
    let folders = Folders::new(
        sandbox
            .mounts
            .iter()
            .map(|mount| (mount.guest.clone(), mount.host.clone())),
    );
    let plugin = Arc::new(Running {
        sandbox,
        folders,
        host_calls,
        failed,
        pre: OnceLock::new(),
        engine: engine.clone(),
        threads: AtomicUsize::new(0),
        next_thread: AtomicI32::new(1),
        max_threads: (cores * 4).clamp(16, 256),
    });
    let mut store = plugin.store()?;
    if let Some((module_name, field, ty)) = memory_import(&module) {
        if !ty.is_shared() {
            bail!("it imports a memory that isn't shared");
        }
        let memory = SharedMemory::new(&engine, ty)?;
        linker.define(&store, &module_name, &field, memory)?;
    }
    let pre = linker
        .instantiate_pre(&module)
        .map_err(anyhow::Error::from)
        .context("it isn't a Tarkka plugin")?;
    plugin.pre.set(pre.clone()).ok();
    let instance = pre.instantiate(&mut store)?;
    if let Ok(initialize) = instance.get_typed_func::<(), ()>(&mut store, abi::INITIALIZE) {
        initialize.call(&mut store, ())?;
    }
    let version = instance
        .get_typed_func::<(), u32>(&mut store, abi::PROTOCOL)
        .map_err(anyhow::Error::from)
        .context("it doesn't say which protocol it was built with")?
        .call(&mut store, ())?;
    if version != plugin_protocol::VERSION {
        bail!(
            "it was built with version {version} of the plugin protocol, and this Tarkka has \
             version {}",
            plugin_protocol::VERSION
        );
    }
    let memory = GuestMemory::of(instance.get_export(&mut store, "memory"))?;
    Ok(Instance {
        alloc: instance.get_typed_func(&mut store, abi::ALLOC)?,
        free: instance.get_typed_func(&mut store, abi::FREE)?,
        call: instance.get_typed_func(&mut store, abi::CALL)?,
        memory,
        store,
    })
}

/// Compiles the module at `path`, unless the same bytes were compiled into `cache` before.
pub(crate) fn compile(engine: &Engine, path: &Path, cache: Option<&Path>) -> Result<Module> {
    let bytes = fs::read(path).with_context(|| format!("Couldn't read {}", path.display()))?;
    let key: String = Sha256::digest(&bytes)
        .iter()
        .map(|byte| format!("{byte:02x}"))
        .collect();
    let file = cache.map(|cache| cache.join(format!("{key}.cwasm")));
    // SAFETY: only Tarkka writes the cache folder, with what `Module::serialize` made, and `save`
    // renames each file into place whole. Wasmtime refuses one from another version or
    // configuration, which is then compiled again.
    let cached = file
        .as_ref()
        .filter(|file| file.is_file())
        .and_then(|file| unsafe { Module::deserialize_file(engine, file) }.ok());
    if let Some(module) = cached {
        return Ok(module);
    }
    let module = Module::new(engine, &bytes)
        .map_err(anyhow::Error::from)
        .with_context(|| format!("{} isn't a WebAssembly module", path.display()))?;
    if let Some(file) = &file {
        // Compiling again next time is all a failure costs.
        save(&module, file).ok();
    }
    Ok(module)
}

/// Writes `module`, compiled, to `file`, whole or not at all.
fn save(module: &Module, file: &Path) -> Result<()> {
    let folder = file.parent().context("the file is in a folder")?;
    fs::create_dir_all(folder)?;
    let partial = file.with_extension(format!("{}.partial", std::process::id()));
    fs::write(&partial, module.serialize()?)?;
    fs::rename(&partial, file).inspect_err(|_| {
        fs::remove_file(&partial).ok();
    })?;
    Ok(())
}

/// Where `module` imports its memory from, and its type, when it imports one.
fn memory_import(module: &Module) -> Option<(String, String, wasmtime::MemoryType)> {
    module.imports().find_map(|import| match import.ty() {
        ExternType::Memory(ty) => Some((import.module().to_owned(), import.name().to_owned(), ty)),
        _ => None,
    })
}

impl Instance {
    /// Answers the encoded `request`, returning the encoded reply. An error is a trap, after
    /// which the plugin can't be used.
    pub fn call(&mut self, request: &[u8]) -> Result<Vec<u8>> {
        let len = u32::try_from(request.len()).context("the request is too large")?;
        let ptr = self.alloc.call(&mut self.store, len)?;
        self.memory.write(&mut self.store, ptr, request)?;
        let (ptr, len) = abi::unpack(self.call.call(&mut self.store, (ptr, len))?);
        let reply = self.memory.read(&self.store, ptr, len)?;
        if len > 0 {
            self.free.call(&mut self.store, (ptr, len))?;
        }
        Ok(reply)
    }
}

/// A plugin's memory, as one of its instances exports it.
enum GuestMemory {
    Own(Memory),
    Shared(SharedMemory),
}

impl GuestMemory {
    fn of(export: Option<Extern>) -> Result<Self> {
        match export {
            Some(Extern::Memory(memory)) => Ok(Self::Own(memory)),
            Some(Extern::SharedMemory(memory)) => Ok(Self::Shared(memory)),
            _ => Err(anyhow!("it doesn't export its memory")),
        }
    }

    fn range(size: usize, ptr: u32, len: u32) -> Result<Range<usize>> {
        let start = ptr as usize;
        let end = start + len as usize;
        if end > size {
            bail!("it pointed past the end of its memory");
        }
        Ok(start..end)
    }

    /// A copy of the `len` bytes at `ptr`, taken before anything reads them.
    fn read(&self, store: impl AsContext, ptr: u32, len: u32) -> Result<Vec<u8>> {
        match self {
            Self::Own(memory) => {
                let data = memory.data(store.as_context());
                Ok(data[Self::range(data.len(), ptr, len)?].to_vec())
            }
            Self::Shared(memory) => {
                let data = memory.data();
                let cells = &data[Self::range(data.len(), ptr, len)?];
                let mut copy = vec![0; cells.len()];
                // SAFETY: the cells are in bounds, and `copy` is as long. Another of the plugin's
                // threads can write them meanwhile, which can only make the copy wrong, and the
                // copy is checked as it's decoded.
                unsafe {
                    std::ptr::copy_nonoverlapping(
                        std::cell::UnsafeCell::raw_get(cells.as_ptr()),
                        copy.as_mut_ptr(),
                        cells.len(),
                    );
                }
                Ok(copy)
            }
        }
    }

    fn write(&self, mut store: impl AsContextMut, ptr: u32, bytes: &[u8]) -> Result<()> {
        let len = u32::try_from(bytes.len())?;
        match self {
            Self::Own(memory) => {
                let data = memory.data_mut(store.as_context_mut());
                let range = Self::range(data.len(), ptr, len)?;
                data[range].copy_from_slice(bytes);
            }
            Self::Shared(memory) => {
                let data = memory.data();
                let cells = &data[Self::range(data.len(), ptr, len)?];
                // SAFETY: as in `read`, and the plugin gave these bytes to write.
                unsafe {
                    std::ptr::copy_nonoverlapping(
                        bytes.as_ptr(),
                        std::cell::UnsafeCell::raw_get(cells.as_ptr()),
                        bytes.len(),
                    );
                }
            }
        }
        Ok(())
    }
}

/// `tarkka.call`: answers a request from any of the plugin's threads.
fn host_call(mut caller: Caller<'_, Guest>, ptr: u32, len: u32) -> wasmtime::Result<u64> {
    (|| -> Result<u64> {
        let memory = GuestMemory::of(caller.get_export("memory"))?;
        let request = memory.read(&caller, ptr, len)?;
        let plugin = &caller.data().plugin;
        // Files are read here, where the plugin's folders are, and everything else is Tarkka's
        // to answer.
        let reply = match plugin_protocol::decode::<host::Request>(&request) {
            Ok(host::Request::ListFiles(call)) => {
                plugin_protocol::encode(&plugin.folders.list_files(call))
            }
            Ok(host::Request::ReadFiles(call)) => {
                plugin_protocol::encode(&plugin.folders.read_files(call))
            }
            _ => (plugin.host_calls)(request)?,
        };
        if reply.is_empty() {
            return Ok(0);
        }
        let len = u32::try_from(reply.len())?;
        let alloc = caller
            .get_export(abi::ALLOC)
            .and_then(Extern::into_func)
            .context("it doesn't export tarkka_alloc")?
            .typed::<u32, u32>(&caller)?;
        let ptr = alloc.call(&mut caller, len)?;
        memory.write(&mut caller, ptr, &reply)?;
        Ok(abi::pack(ptr, len))
    })()
    .map_err(wasmtime::Error::from_anyhow)
}

impl Running {
    /// A store for one of the plugin's threads, with WASI of its own lending the same folders in
    /// the same order, so they have the same descriptors on every thread.
    fn store(self: &Arc<Self>) -> Result<Store<Guest>> {
        let mut wasi = WasiCtx::builder();
        // Standard output is how the host talks to Tarkka, so what the plugin prints goes to
        // standard error, which is for whoever's debugging it.
        wasi.stdout(std::io::stderr()).inherit_stderr();
        // Files are read on the plugin's own thread rather than handed to another, which costs
        // more than most reads. These apply to the folders lent after them.
        wasi.allow_blocking_current_thread(true).max_io_size(MAX_IO);
        for mount in &self.sandbox.mounts {
            let perms = if mount.writable {
                FsPerms::ReadWrite
            } else {
                FsPerms::ReadOnly
            };
            wasi.preopened_dir(&mount.host, &mount.guest, perms)
                .map_err(anyhow::Error::from)
                .with_context(|| format!("Couldn't lend it {}", mount.host.display()))?;
        }
        Ok(Store::new(
            &self.engine,
            Guest {
                wasi: wasi.build_p1(),
                plugin: self.clone(),
            },
        ))
    }

    /// `wasi.thread-spawn`: starts a thread at `wasi_thread_start(id, start)`, returning its ID,
    /// or a negative number when it can't.
    fn spawn(self: Arc<Self>, start: i32) -> i32 {
        if self.threads.fetch_add(1, Ordering::AcqRel) >= self.max_threads {
            self.threads.fetch_sub(1, Ordering::AcqRel);
            return -1;
        }
        // wasi-threads IDs are positive and fit in 29 bits.
        let id = self.next_thread.fetch_add(1, Ordering::Relaxed);
        if !(1..0x2000_0000).contains(&id) {
            self.threads.fetch_sub(1, Ordering::AcqRel);
            return -1;
        }
        let plugin = self.clone();
        let spawned = thread::Builder::new()
            .name(format!("plugin thread {id}"))
            .stack_size(THREAD_STACK)
            .spawn(move || {
                let ran = (|| -> Result<()> {
                    let mut store = plugin.store()?;
                    let pre = plugin.pre.get().context("the plugin started")?;
                    let instance = pre.instantiate(&mut store)?;
                    instance
                        .get_typed_func::<(i32, i32), ()>(&mut store, abi::THREAD_START)?
                        .call(&mut store, (id, start))?;
                    Ok(())
                })();
                if let Err(error) = ran {
                    (plugin.failed)(format!("thread {id} failed: {error:#}"));
                }
                plugin.threads.fetch_sub(1, Ordering::AcqRel);
            });
        match spawned {
            Ok(_) => id,
            Err(_) => {
                self.threads.fetch_sub(1, Ordering::AcqRel);
                -1
            }
        }
    }
}
