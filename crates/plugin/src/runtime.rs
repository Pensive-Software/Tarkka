//! Compiles plugins' WebAssembly modules and runs them in a sandbox, calling them through the
//! calling convention in the `plugin-protocol` crate.
//!
//! A module gets only the folders a [`Sandbox`] lends it. It has no environment variables,
//! standard input or network, and what it prints goes to Tarkka's standard error. It runs until
//! its [`Instance`] is dropped or [`Stop::stop`] interrupts it.
//!
//! A module that imports a shared memory can start threads. Each is another instance of the
//! module on a thread of its own, sharing the memory, with WASI files of its own lending the same
//! folders. When any of them traps, every one stops.

use std::{
    collections::HashMap,
    fs,
    num::NonZeroUsize,
    ops::Range,
    path::{Path, PathBuf},
    sync::{
        Arc, Condvar, Mutex, MutexGuard, OnceLock, PoisonError,
        atomic::{AtomicBool, AtomicI32, Ordering},
    },
    thread,
    time::{Duration, Instant},
};

use anyhow::{Context as _, Result, anyhow, bail};
use plugin_protocol::{Call, LogLevel, abi, calls, decode, encode, host};
use sha2::{Digest, Sha256};
use wasmtime::{
    AsContext, AsContextMut, Caller, Config, Engine, Extern, ExternType, InstancePre, Linker,
    Memory, Module, SharedMemory, Store, TypedFunc, UpdateDeadline,
};
use wasmtime_wasi::{FsPerms, WasiCtx, p1::WasiP1Ctx};

use crate::language::Shared;

/// The stack a plugin's thread runs on. Analysis can recurse deeply, as when inferring nested
/// generic types, so it's far larger than a thread's usual 2 MiB.
pub(crate) const THREAD_STACK: usize = 64 << 20;
/// How deep the plugin's own calls can go, which must fit in [`THREAD_STACK`] with room for
/// Tarkka's calls.
const WASM_STACK: usize = 32 << 20;
/// The most a plugin reads or writes of a file in one WASI call. WASI's default of 64 KiB makes
/// reading a large file, such as a jar, many calls.
const MAX_IO: NonZeroUsize = NonZeroUsize::new(16 << 20).unwrap();
/// The folder, in the folder servers are installed in, that keeps modules compiled before.
pub(crate) const COMPILED: &str = "plugin-modules";

/// Compiles and instantiates modules, keeping each one it compiled so a second start is quick.
pub struct Runtime {
    engine: Engine,
    linker: Linker<Guest>,
    /// By the SHA-256 of the module's bytes.
    compiled: Mutex<HashMap<[u8; 32], Module>>,
}

/// What a module can reach.
#[derive(Clone, Debug, Default)]
pub struct Sandbox {
    pub mounts: Vec<Mount>,
}

/// A folder on this machine that a module sees at another path.
#[derive(Clone, Debug)]
pub struct Mount {
    pub host: PathBuf,
    /// Where the module sees it, such as `/workspace`.
    pub guest: String,
    /// Whether the module can change what's in it, rather than only read it.
    pub writable: bool,
}

/// What [`Runtime::instantiate`] starts.
pub(crate) struct Launch<'a> {
    /// The plugin's name, for its log and its threads.
    pub name: &'a str,
    pub module: &'a Path,
    pub sandbox: &'a Sandbox,
    /// Where compiled modules are kept between runs, if anywhere.
    pub compiled: Option<&'a Path>,
    /// The language server session it serves, which its events go to.
    pub language: Option<Arc<Shared>>,
    /// Called once if one of its threads fails, with why. The thread Tarkka calls from learns
    /// at its next call.
    pub failed: Box<dyn Fn(String) + Send + Sync>,
}

/// The instance Tarkka calls a plugin through, on the thread that made it.
pub(crate) struct Instance {
    store: Store<Guest>,
    memory: GuestMemory,
    alloc: TypedFunc<u32, u32>,
    free: TypedFunc<(u32, u32), ()>,
    call: TypedFunc<(u32, u32), u64>,
}

/// What each of a plugin's stores holds: one for each thread.
pub(crate) struct Guest {
    wasi: WasiP1Ctx,
    plugin: Arc<Running>,
}

/// What every thread of a running plugin shares.
struct Running {
    engine: Engine,
    name: String,
    sandbox: Sandbox,
    language: Option<Arc<Shared>>,
    /// When the module imports one.
    memory: Option<SharedMemory>,
    /// Set before anything in the plugin runs.
    pre: OnceLock<InstancePre<Guest>>,
    /// Set when every thread must stop.
    kill: AtomicBool,
    /// Why the plugin failed, if one of its threads did.
    failure: Mutex<Option<String>>,
    failed: Box<dyn Fn(String) + Send + Sync>,
    /// How many threads run the plugin's code, the one Tarkka calls from included.
    live: Mutex<usize>,
    left: Condvar,
    next_thread: AtomicI32,
    /// The most threads it can have started at once.
    max_threads: usize,
}

impl Runtime {
    pub fn new() -> Result<Self> {
        let mut config = Config::new();
        config
            .epoch_interruption(true)
            .max_wasm_stack(WASM_STACK)
            // WASI's async support is compiled in, and checks the stack against this, though
            // nothing here runs async.
            .async_stack_size(WASM_STACK + (2 << 20))
            .wasm_threads(true)
            .shared_memory(true);
        let engine = Engine::new(&config)?;
        let mut linker = Linker::new(&engine);
        wasmtime_wasi::p1::add_to_linker_sync(&mut linker, |guest: &mut Guest| &mut guest.wasi)?;
        linker.func_wrap(abi::IMPORT_MODULE, abi::HOST_CALL, host_call)?;
        linker.func_wrap(
            "wasi",
            "thread-spawn",
            |caller: Caller<'_, Guest>, start: i32| caller.data().plugin.clone().spawn(start),
        )?;
        Ok(Self {
            engine,
            linker,
            compiled: Mutex::new(HashMap::new()),
        })
    }

    /// Compiles the module at `path`, unless it compiled the same bytes before, in this run or,
    /// when there's a `cache` folder, in another. A large one can take seconds.
    pub fn compile(&self, path: &Path, cache: Option<&Path>) -> Result<Module> {
        let bytes = fs::read(path).with_context(|| format!("Couldn't read {}", path.display()))?;
        let key: [u8; 32] = Sha256::digest(&bytes).into();
        if let Some(module) = self.compiled().get(&key) {
            return Ok(module.clone());
        }
        let file = cache.map(|cache| {
            let name: String = key.iter().map(|byte| format!("{byte:02x}")).collect();
            cache.join(format!("{name}.cwasm"))
        });
        // SAFETY: only Tarkka writes the cache folder, with what `Module::serialize` made, and
        // `save` renames each file into place whole. Wasmtime refuses one from another version
        // or configuration, which is then compiled again.
        let cached = file
            .as_ref()
            .filter(|file| file.is_file())
            .and_then(|file| unsafe { Module::deserialize_file(&self.engine, file) }.ok());
        let module = match cached {
            Some(module) => module,
            None => {
                let module = Module::new(&self.engine, &bytes)
                    .map_err(anyhow::Error::from)
                    .with_context(|| format!("{} isn't a WebAssembly module", path.display()))?;
                if let Some(file) = &file {
                    // Compiling again next time is all a failure costs.
                    save(&module, file).ok();
                }
                module
            }
        };
        self.compiled().insert(key, module.clone());
        Ok(module)
    }

    fn compiled(&self) -> MutexGuard<'_, HashMap<[u8; 32], Module>> {
        self.compiled.lock().unwrap_or_else(PoisonError::into_inner)
    }

    /// Instantiates a plugin's module, as `launch` says, on the calling thread, which is the one
    /// Tarkka calls it from after.
    pub(crate) fn instantiate(&self, launch: Launch<'_>) -> Result<(Instance, Stop)> {
        let name = launch.name;
        let module = self.compile(launch.module, launch.compiled)?;
        let import = shared_memory(&self.engine, &module)
            .with_context(|| format!("{name} isn't a Tarkka plugin"))?;
        let cores = thread::available_parallelism().map_or(1, NonZeroUsize::get);
        let plugin = Arc::new(Running {
            engine: self.engine.clone(),
            name: name.into(),
            sandbox: launch.sandbox.clone(),
            language: launch.language,
            memory: import.as_ref().map(|(.., memory)| memory.clone()),
            pre: OnceLock::new(),
            kill: AtomicBool::new(false),
            failure: Mutex::new(None),
            failed: launch.failed,
            live: Mutex::new(0),
            left: Condvar::new(),
            next_thread: AtomicI32::new(1),
            max_threads: (cores * 4).clamp(16, 256),
        });
        let mut store = plugin.store()?;
        let mut linker = self.linker.clone();
        if let Some((module_name, field, memory)) = import {
            linker.define(&store, &module_name, &field, memory)?;
        }
        let pre = linker
            .instantiate_pre(&module)
            .map_err(anyhow::Error::from)
            .with_context(|| format!("{name} isn't a Tarkka plugin"))?;
        plugin.pre.set(pre.clone()).ok();
        // Counted before it can start a thread, so stopping waits for it too.
        plugin.enter();
        let stop = Stop {
            plugin: plugin.clone(),
        };
        let instance = (|| -> Result<Instance> {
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
                    "it was built with version {version} of the plugin protocol, and this Tarkka \
                     has version {}",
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
        })();
        match instance {
            Ok(instance) => Ok((instance, stop)),
            Err(error) => {
                stop.stop();
                plugin.leave();
                Err(error.context(format!("{name} isn't a Tarkka plugin, or couldn't start")))
            }
        }
    }
}

impl std::fmt::Debug for Runtime {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Runtime").finish_non_exhaustive()
    }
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

/// The shared memory the module's threads use, when it imports one, with where it imports it
/// from.
fn shared_memory(
    engine: &Engine,
    module: &Module,
) -> Result<Option<(String, String, SharedMemory)>> {
    let Some((module_name, field, ty)) = module.imports().find_map(|import| match import.ty() {
        ExternType::Memory(ty) => Some((import.module().to_owned(), import.name().to_owned(), ty)),
        _ => None,
    }) else {
        return Ok(None);
    };
    if !ty.is_shared() {
        bail!("it imports a memory that isn't shared");
    }
    Ok(Some((module_name, field, SharedMemory::new(engine, ty)?)))
}

impl Instance {
    /// Makes `call`. An error is a trap, or a reply Tarkka can't read, after which the plugin
    /// can't be used.
    pub fn call<C: Call + Into<calls::Request>>(&mut self, call: C) -> Result<C::Reply> {
        let request = encode(&call.into());
        let len = u32::try_from(request.len()).context("the request is too large")?;
        let ptr = self.alloc.call(&mut self.store, len)?;
        self.memory.write(&mut self.store, ptr, &request)?;
        let (ptr, len) = abi::unpack(self.call.call(&mut self.store, (ptr, len))?);
        let reply = self.memory.read(&self.store, ptr, len)?;
        if len > 0 {
            self.free.call(&mut self.store, (ptr, len))?;
        }
        decode(&reply).context("it answered with something Tarkka couldn't read")
    }

    /// Why the plugin failed, when one of its other threads trapped. A call that fails after
    /// one did failed because of it.
    pub fn failure(&self) -> Option<String> {
        self.store
            .data()
            .plugin
            .failure
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .clone()
    }
}

impl Drop for Instance {
    fn drop(&mut self) {
        self.store.data().plugin.leave();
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
                // threads can write them meanwhile, which can only make the copy wrong, and
                // the copy is checked as it's decoded.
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
                // SAFETY: as in `read`, and the plugin gave Tarkka these bytes to write.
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
        let request: host::Request = decode(&memory.read(&caller, ptr, len)?)
            .context("it asked for something Tarkka couldn't read")?;
        let plugin = caller.data().plugin.clone();
        let reply = request.answer(&mut HostCalls { plugin: &plugin });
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

/// Answers what a plugin asks of Tarkka.
struct HostCalls<'a> {
    plugin: &'a Running,
}

impl host::Handler for HostCalls<'_> {
    fn log(&mut self, call: host::Log) {
        let level = match call.level {
            LogLevel::Error => "error",
            LogLevel::Warning => "warning",
            LogLevel::Info => "info",
            LogLevel::Debug => "debug",
        };
        eprintln!("{} {level}: {}", self.plugin.name, call.message);
    }

    fn publish_diagnostics(&mut self, call: host::PublishDiagnostics) {
        if let Some(language) = &self.plugin.language {
            language.publish_diagnostics(call);
        }
    }

    fn refresh(&mut self, _: host::Refresh) {
        if let Some(language) = &self.plugin.language {
            language.refresh();
        }
    }
}

impl Running {
    /// A store for one of the plugin's threads, with WASI of its own lending the same folders in
    /// the same order, so they have the same descriptors on every thread.
    fn store(self: &Arc<Self>) -> Result<Store<Guest>> {
        let mut wasi = WasiCtx::builder();
        // What it prints is for whoever's debugging it, as standard error is.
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
                .with_context(|| {
                    format!("Couldn't lend {} to {}", mount.host.display(), self.name)
                })?;
        }
        let mut store = Store::new(
            &self.engine,
            Guest {
                wasi: wasi.build_p1(),
                plugin: self.clone(),
            },
        );
        // Every bump of the engine's epoch checks whether this plugin was stopped, and only
        // stopping bumps it, so a running plugin pays nothing.
        store.set_epoch_deadline(1);
        let plugin = self.clone();
        store.epoch_deadline_callback(move |_| {
            Ok(if plugin.kill.load(Ordering::Acquire) {
                UpdateDeadline::Interrupt
            } else {
                UpdateDeadline::Continue(1)
            })
        });
        Ok(store)
    }

    fn live(&self) -> MutexGuard<'_, usize> {
        self.live.lock().unwrap_or_else(PoisonError::into_inner)
    }

    fn enter(&self) {
        *self.live() += 1;
    }

    fn leave(&self) {
        *self.live() -= 1;
        self.left.notify_all();
    }

    /// `wasi.thread-spawn`: starts a thread at `wasi_thread_start(id, start)`, returning its ID,
    /// or a negative number when it can't.
    fn spawn(self: Arc<Self>, start: i32) -> i32 {
        if self.kill.load(Ordering::Acquire) {
            return -1;
        }
        {
            let mut live = self.live();
            // The thread Tarkka calls from is one of them.
            if *live > self.max_threads {
                return -1;
            }
            *live += 1;
        }
        // wasi-threads IDs are positive and fit in 29 bits.
        let id = self.next_thread.fetch_add(1, Ordering::Relaxed);
        if !(1..0x2000_0000).contains(&id) {
            self.leave();
            return -1;
        }
        let plugin = self.clone();
        let spawned = thread::Builder::new()
            .name(format!("{} plugin thread {id}", self.name))
            .stack_size(THREAD_STACK)
            .spawn(move || {
                let leaving = Leaving(plugin.clone());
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
                    plugin.fail(format!("thread {id} failed: {error:#}"));
                }
                drop(leaving);
            });
        match spawned {
            Ok(_) => id,
            Err(_) => {
                self.leave();
                -1
            }
        }
    }

    /// Stops every thread because one failed, unless the plugin was stopping anyway.
    fn fail(self: &Arc<Self>, reason: String) {
        if self.kill.load(Ordering::Acquire) {
            return;
        }
        self.failure
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .get_or_insert(reason.clone());
        if self.stop() {
            (self.failed)(reason);
        }
    }

    /// Interrupts every thread at its next loop or call, returning whether it was running.
    fn stop(self: &Arc<Self>) -> bool {
        if self.kill.swap(true, Ordering::AcqRel) {
            return false;
        }
        self.engine.increment_epoch();
        let plugin = self.clone();
        thread::Builder::new()
            .name(format!("{} plugin stop", self.name))
            .spawn(move || plugin.interrupt_until_gone())
            .ok();
        true
    }

    /// Interrupts the plugin's threads until none is left.
    ///
    /// A thread can miss one bump of the epoch, as when it was starting meanwhile and its
    /// deadline is past it, so this bumps it until every thread is gone. A thread waiting on the
    /// memory makes no loops or calls, so it never sees a bump, and Wasmtime can't wake every
    /// waiter at once, so this also wakes each address in turn.
    fn interrupt_until_gone(&self) {
        let started = Instant::now();
        loop {
            self.engine.increment_epoch();
            let live = self.live();
            let left = self
                .left
                .wait_timeout_while(live, Duration::from_millis(10), |live| *live > 0)
                .unwrap_or_else(PoisonError::into_inner)
                .0;
            if *left == 0 {
                return;
            }
            drop(left);
            // Most threads are running, not waiting, and stop on their own.
            if started.elapsed() < Duration::from_millis(100) {
                continue;
            }
            if let Some(memory) = &self.memory {
                let size = memory.data_size() as u64;
                for address in (0..size).step_by(4) {
                    memory.atomic_notify(address, u32::MAX).ok();
                    if address % (1 << 20) == 0 && *self.live() == 0 {
                        return;
                    }
                }
            }
        }
    }
}

/// Counts a plugin's thread out when it ends, even by a panic in Tarkka's side.
struct Leaving(Arc<Running>);

impl Drop for Leaving {
    fn drop(&mut self) {
        if thread::panicking() {
            self.0
                .fail("Tarkka's side of one of its threads failed".into());
        }
        self.0.leave();
    }
}

/// Interrupts a plugin's calls, on every thread.
#[derive(Clone)]
pub(crate) struct Stop {
    plugin: Arc<Running>,
}

impl Stop {
    /// Traps the plugin's calls in progress at their next loop or call, and every call after.
    pub fn stop(&self) {
        self.plugin.stop();
    }
}

#[cfg(test)]
mod tests {
    use plugin_protocol::{DocumentId, ServerId};

    use super::*;
    use crate::fixtures::test_module;

    #[test]
    fn stopping_ends_threads_that_wait_forever() {
        let runtime = Runtime::new().unwrap();
        let module = test_module();
        let (mut instance, stop) = runtime
            .instantiate(Launch {
                name: "test-plugin",
                module: &module,
                sandbox: &Sandbox::default(),
                compiled: None,
                language: None,
                failed: Box::new(|_| {}),
            })
            .unwrap();
        let id = instance
            .call(calls::Start {
                id: "test-server".into(),
                options: Vec::new(),
                threads: 1,
            })
            .unwrap()
            .unwrap();
        assert_eq!(id, ServerId(0));
        let document = instance
            .call(calls::Open {
                server: id,
                path: "a.rs".into(),
                language: "rust".into(),
                text: "idle-thread".into(),
            })
            .unwrap()
            .unwrap();
        assert_eq!(document, DocumentId(0));
        let hover = instance
            .call(calls::Hover {
                document,
                offset: 0,
            })
            .unwrap()
            .unwrap()
            .unwrap();
        assert_eq!(hover.markdown, "started");
        let plugin = stop.plugin.clone();
        assert_eq!(*plugin.live(), 2);

        stop.stop();
        drop(instance);
        let deadline = Instant::now() + Duration::from_secs(30);
        while *plugin.live() > 0 {
            assert!(Instant::now() < deadline, "a thread never stopped");
            thread::sleep(Duration::from_millis(10));
        }
    }
}
