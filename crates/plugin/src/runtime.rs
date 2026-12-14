//! Compiles plugins' components and instantiates them against the `plugin` world in
//! `wit/plugin.wit`, in a sandbox.
//!
//! A component gets only the folders a [`Sandbox`] lends it. It has no environment variables,
//! standard input or network, and what it prints goes to Tarkka's standard error. It runs until
//! its instance is dropped or [`Stop::stop`] interrupts it.

use std::{
    collections::HashMap,
    fs,
    path::{Path, PathBuf},
    sync::{
        Arc, Mutex, MutexGuard, PoisonError,
        atomic::{AtomicBool, Ordering},
    },
};

use anyhow::{Context as _, Result};
use sha2::{Digest, Sha256};
use wasmtime::{
    Config, Engine, Store, UpdateDeadline,
    component::{Component, HasSelf, Linker, ResourceTable},
};
use wasmtime_wasi::{FsPerms, WasiCtx, WasiCtxView, WasiView};

use crate::bindings::{self, tarkka::plugin::host::LogLevel};
use crate::language::Shared;

/// The stack a component's thread runs on. Analysis can recurse deeply, as when inferring nested
/// generic types, so it's far larger than a thread's usual 2 MiB.
pub(crate) const THREAD_STACK: usize = 64 << 20;
/// How deep the component's own calls can go, which must fit in [`THREAD_STACK`] with room for
/// the host's calls.
const WASM_STACK: usize = 32 << 20;

/// Compiles and instantiates components, keeping each one it compiled so a second start is
/// quick.
pub struct Runtime {
    engine: Engine,
    linker: Linker<Guest>,
    /// By the SHA-256 of the component's bytes.
    compiled: Mutex<HashMap<[u8; 32], Component>>,
}

/// What a component can reach.
#[derive(Clone, Debug, Default)]
pub struct Sandbox {
    pub mounts: Vec<Mount>,
}

/// A folder on this machine that a component sees at another path.
#[derive(Clone, Debug)]
pub struct Mount {
    pub host: PathBuf,
    /// Where the component sees it, such as `/workspace`.
    pub guest: String,
    /// Whether the component can change what's in it, rather than only read it.
    pub writable: bool,
}

/// An instance of a plugin's component, with the store it lives in.
pub(crate) struct Instance {
    pub store: Store<Guest>,
    pub bindings: bindings::Plugin,
}

/// What a component's calls into Tarkka reach.
pub(crate) struct Guest {
    ctx: WasiCtx,
    table: ResourceTable,
    /// The plugin's name, for its log.
    name: String,
    /// The language server session it serves, which its events go to.
    pub language: Option<Arc<Shared>>,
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
            .wasm_component_model(true);
        let engine = Engine::new(&config).map_err(anyhow::Error::from)?;
        let mut linker = Linker::new(&engine);
        wasmtime_wasi::p2::add_to_linker_sync(&mut linker).map_err(anyhow::Error::from)?;
        bindings::Plugin::add_to_linker::<Guest, HasSelf<Guest>>(&mut linker, |guest| guest)
            .map_err(anyhow::Error::from)?;
        Ok(Self {
            engine,
            linker,
            compiled: Mutex::new(HashMap::new()),
        })
    }

    /// Compiles the component at `path`, unless it compiled the same bytes before. A large one
    /// can take seconds.
    pub fn compile(&self, path: &Path) -> Result<Component> {
        let bytes = fs::read(path).with_context(|| format!("Couldn't read {}", path.display()))?;
        let key: [u8; 32] = Sha256::digest(&bytes).into();
        if let Some(component) = self.compiled().get(&key) {
            return Ok(component.clone());
        }
        let component = Component::new(&self.engine, &bytes)
            .map_err(anyhow::Error::from)
            .with_context(|| format!("{} isn't a WebAssembly component", path.display()))?;
        self.compiled().insert(key, component.clone());
        Ok(component)
    }

    fn compiled(&self) -> MutexGuard<'_, HashMap<[u8; 32], Component>> {
        self.compiled.lock().unwrap_or_else(PoisonError::into_inner)
    }

    /// Instantiates the component at `path`, from the plugin called `name`, in `sandbox`. Its
    /// language events go to `language`.
    pub(crate) fn instantiate(
        &self,
        name: &str,
        path: &Path,
        sandbox: &Sandbox,
        language: Option<Arc<Shared>>,
    ) -> Result<(Instance, Stop)> {
        let component = self.compile(path)?;
        let mut wasi = WasiCtx::builder();
        // What it prints is for whoever's debugging it, as standard error is.
        wasi.stdout(std::io::stderr()).inherit_stderr();
        for mount in &sandbox.mounts {
            let perms = if mount.writable {
                FsPerms::ReadWrite
            } else {
                FsPerms::ReadOnly
            };
            wasi.preopened_dir(&mount.host, &mount.guest, perms)
                .map_err(anyhow::Error::from)
                .with_context(|| format!("Couldn't lend {} to {name}", mount.host.display()))?;
        }
        let mut store = Store::new(
            &self.engine,
            Guest {
                ctx: wasi.build(),
                table: ResourceTable::new(),
                name: name.into(),
                language,
            },
        );
        let kill = Arc::new(AtomicBool::new(false));
        // Every bump of the engine's epoch checks whether this component was stopped, and only
        // stopping bumps it, so a running component pays nothing.
        store.set_epoch_deadline(1);
        let killed = kill.clone();
        store.epoch_deadline_callback(move |_| {
            Ok(if killed.load(Ordering::Acquire) {
                UpdateDeadline::Interrupt
            } else {
                UpdateDeadline::Continue(1)
            })
        });
        let bindings = bindings::Plugin::instantiate(&mut store, &component, &self.linker)
            .map_err(anyhow::Error::from)
            .with_context(|| format!("{name} isn't a Tarkka plugin, or is for another version"))?;
        let stop = Stop {
            kill,
            engine: self.engine.clone(),
        };
        Ok((Instance { store, bindings }, stop))
    }
}

impl std::fmt::Debug for Runtime {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Runtime").finish_non_exhaustive()
    }
}

impl WasiView for Guest {
    fn ctx(&mut self) -> WasiCtxView<'_> {
        WasiCtxView {
            ctx: &mut self.ctx,
            table: &mut self.table,
        }
    }
}

impl bindings::tarkka::plugin::host::Host for Guest {
    fn log(&mut self, level: LogLevel, message: String) {
        let level = match level {
            LogLevel::Error => "error",
            LogLevel::Warning => "warning",
            LogLevel::Info => "info",
            LogLevel::Debug => "debug",
        };
        eprintln!("{} {level}: {message}", self.name);
    }
}

/// Interrupts a component's calls.
pub(crate) struct Stop {
    kill: Arc<AtomicBool>,
    engine: Engine,
}

impl Stop {
    /// Traps the component's call in progress at its next loop or call, and every call after.
    pub fn stop(&self) {
        self.kill.store(true, Ordering::Release);
        self.engine.increment_epoch();
    }
}
