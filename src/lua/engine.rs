use std::{
    collections::{BTreeMap, HashMap, HashSet},
    fs,
    path::{Component, Path, PathBuf},
    sync::{
        Arc,
        atomic::{AtomicI64, Ordering},
    },
};

use mlua::{
    Error as MluaError, Function, HookTriggers, Lua, LuaOptions, LuaSerdeExt, StdLib, Table, Value,
    VmState,
};
use thiserror::Error;
use tokio::sync::{Mutex, RwLock, Semaphore};

use super::{
    command_groups::CommandGroups,
    install_xml::{InstallManifest, InstallModuleEntry},
    model::{
        LuaAction, LuaCommandDefinition, LuaCommandOption, LuaEventContext, LuaExecutionContext,
        LuaModuleManifest, LuaOptionKind,
    },
};

const MAX_ACTIONS_PER_EXECUTION: usize = 25;
use crate::discord::commands::MAX_LUA_COMMANDS;
const MAX_OPTIONS_PER_LEVEL: usize = 25;
const MAX_DISCOVERY_DEPTH: usize = 16;
const MAX_DISCOVERY_FILES: usize = 512;
pub const MAX_MODULE_SOURCE_BYTES: u64 = 1024 * 1024;
pub const MAX_DEFAULT_CONFIG_BYTES: u64 = 256 * 1024;
pub const MAX_REGISTRY_SOURCE_BYTES: u64 = 16 * 1024 * 1024;

#[derive(Clone, Copy, Debug)]
pub struct LuaLimits {
    pub memory_bytes: usize,
    pub instruction_limit: i64,
    pub hook_granularity: u32,
}

#[derive(Clone)]
pub struct LuaEngine {
    scripts_dir: Arc<PathBuf>,
    limits: LuaLimits,
    registry: Arc<RwLock<Registry>>,
    reload_lock: Arc<Mutex<()>>,
    execution_slots: Arc<Semaphore>,
    guild_slots: Arc<dashmap::DashMap<String, Arc<Semaphore>>>,
    max_parallel: usize,
    max_per_guild: usize,
    command_timeout: std::time::Duration,
}

#[derive(Default)]
struct Registry {
    modules: BTreeMap<String, Arc<LoadedModule>>,
    command_to_module: HashMap<String, String>,
    command_groups: CommandGroups,
    event_to_modules: HashMap<String, Vec<String>>,
    installer_manifest: Option<InstallManifest>,
}

impl Registry {
    fn command_declarations(&self) -> impl Iterator<Item = (&str, &[LuaCommandDefinition])> {
        self.modules.iter().filter_map(|(id, module)| {
            let commands = &module.manifest.commands;
            (!commands.is_empty()).then_some((id.as_str(), commands.as_slice()))
        })
    }
}

#[derive(Clone)]
struct LoadedModule {
    manifest: LuaModuleManifest,
    source: Arc<str>,
    display_name: Arc<str>,
    config_validator: Arc<jsonschema::Validator>,
    default_config: serde_json::Value,
    #[allow(dead_code)]
    installer_entry: Option<InstallModuleEntry>,
}

/// Holds the exact module revision used to resolve and authorize an invocation.
pub(crate) struct LuaCommandRoute {
    module: Arc<LoadedModule>,
    definition: LuaCommandDefinition,
}

impl LuaCommandRoute {
    pub fn definition(&self) -> &LuaCommandDefinition {
        &self.definition
    }

    pub fn module_id(&self) -> &str {
        &self.module.manifest.id
    }

    pub fn default_enabled(&self) -> bool {
        self.module.manifest.default_enabled
    }

    pub fn default_config(&self) -> serde_json::Value {
        self.module.default_config.clone()
    }
}

#[derive(Debug, Error)]
pub enum LuaEngineError {
    #[error("invalid install.xml at {path}: {message}")]
    InvalidInstallXml { path: PathBuf, message: String },
    #[error("cannot read Lua scripts from {path}: {source}")]
    Io {
        path: PathBuf,
        #[source]
        source: std::io::Error,
    },
    #[error("Lua runtime error in {script}: {source}")]
    Runtime {
        script: String,
        #[source]
        source: MluaError,
    },
    #[error("invalid Lua module {script}: {message}")]
    InvalidModule { script: String, message: String },
    #[error("Lua command was reloaded before execution")]
    CommandChanged,
    #[error("Lua command declarations changed and require Discord registration")]
    ReloadRequiresRegistration,
    #[error("duplicate Lua module id {0}")]
    DuplicateModule(String),
    #[error("duplicate slash command /{0}")]
    DuplicateCommand(String),
    #[error("invalid config schema in Lua module {script}: {message}")]
    InvalidConfigSchema { script: String, message: String },
    #[error("unknown Lua module {0}")]
    UnknownModuleForConfig(String),
    #[error("unknown Lua module {0}")]
    UnknownModule(String),
    #[error("module {module_id} does not implement command /{command}")]
    UnknownCommand { module_id: String, command: String },
    #[error("module {module_id} does not subscribe to event {event}")]
    UnknownEvent { module_id: String, event: String },
    #[error("Lua execution capacity reached: engine is busy")]
    Busy,
    #[error("Lua execution timed out waiting for available capacity")]
    Timeout,
    #[error("Lua execution task failed: {0}")]
    TaskJoin(#[from] tokio::task::JoinError),
}

impl LuaEngineError {
    #[must_use]
    pub fn is_busy(&self) -> bool {
        matches!(self, Self::Busy | Self::Timeout)
    }
}

impl LuaEngine {
    pub fn load(scripts_dir: impl AsRef<Path>, limits: LuaLimits) -> Result<Self, LuaEngineError> {
        let scripts_dir = scripts_dir.as_ref().to_path_buf();
        let registry = build_registry(&scripts_dir, limits)?;

        let max_parallel = 32;
        let max_per_guild = 8;
        let command_timeout = std::time::Duration::from_millis(3000);

        Ok(Self {
            scripts_dir: Arc::new(scripts_dir),
            limits,
            registry: Arc::new(RwLock::new(registry)),
            reload_lock: Arc::new(Mutex::new(())),
            execution_slots: Arc::new(Semaphore::new(max_parallel)),
            guild_slots: Arc::new(dashmap::DashMap::new()),
            max_parallel,
            max_per_guild,
            command_timeout,
        })
    }

    #[must_use]
    pub fn with_concurrency_limits(
        mut self,
        max_parallel: usize,
        max_per_guild: usize,
        command_timeout_ms: u64,
    ) -> Self {
        let max_parallel = max_parallel.max(1);
        let max_per_guild = max_per_guild.max(1).min(max_parallel);
        let command_timeout = std::time::Duration::from_millis(command_timeout_ms.max(1));

        self.max_parallel = max_parallel;
        self.max_per_guild = max_per_guild;
        self.command_timeout = command_timeout;
        self.execution_slots = Arc::new(Semaphore::new(max_parallel));
        self.guild_slots = Arc::new(dashmap::DashMap::new());
        self
    }

    #[must_use]
    pub fn active_executions(&self) -> usize {
        self.max_parallel
            .saturating_sub(self.execution_slots.available_permits())
    }

    #[must_use]
    pub fn max_parallel(&self) -> usize {
        self.max_parallel
    }

    #[must_use]
    pub fn max_per_guild(&self) -> usize {
        self.max_per_guild
    }

    #[must_use]
    pub fn execution_slots(&self) -> Arc<Semaphore> {
        self.execution_slots.clone()
    }

    pub fn get_guild_semaphore(&self, guild_id: &str) -> Arc<Semaphore> {
        if let Some(sem) = self.guild_slots.get(guild_id) {
            return sem.clone();
        }

        if self.guild_slots.len() > 500 {
            self.guild_slots.retain(|_, sem| {
                Arc::strong_count(sem) > 1 || sem.available_permits() < self.max_per_guild
            });
        }

        self.guild_slots
            .entry(guild_id.to_owned())
            .or_insert_with(|| Arc::new(Semaphore::new(self.max_per_guild)))
            .clone()
    }

    pub async fn reload(&self) -> Result<usize, LuaEngineError> {
        self.reload_inner(false).await
    }

    pub(crate) async fn reload_preserving_commands(&self) -> Result<usize, LuaEngineError> {
        self.reload_inner(true).await
    }

    async fn reload_inner(&self, preserve_commands: bool) -> Result<usize, LuaEngineError> {
        let _reload = self
            .reload_lock
            .try_lock()
            .map_err(|_| LuaEngineError::Busy)?;
        let path = Arc::clone(&self.scripts_dir);
        let limits = self.limits;
        let next = tokio::task::spawn_blocking(move || build_registry(&path, limits)).await??;
        let mut current = self.registry.write().await;
        if preserve_commands
            && !current
                .command_declarations()
                .eq(next.command_declarations())
        {
            return Err(LuaEngineError::ReloadRequiresRegistration);
        }
        let count = next.modules.len();
        *current = next;
        Ok(count)
    }

    pub async fn manifests(&self) -> Vec<LuaModuleManifest> {
        self.registry
            .read()
            .await
            .modules
            .values()
            .map(|module| module.manifest.clone())
            .collect()
    }

    pub async fn command_definitions(&self) -> Vec<super::model::LuaCommandDefinition> {
        self.registry
            .read()
            .await
            .modules
            .values()
            .flat_map(|module| module.manifest.commands.clone())
            .collect()
    }

    pub(crate) async fn slash_command_definitions(&self) -> Vec<super::LuaCommandDefinition> {
        self.registry
            .read()
            .await
            .command_groups
            .definitions
            .clone()
    }

    pub(crate) async fn command_route(
        &self,
        root: &str,
        subcommand: Option<&str>,
        prefix: bool,
    ) -> Option<LuaCommandRoute> {
        let registry = self.registry.read().await;
        let grouped = subcommand.and_then(|leaf| registry.command_groups.resolve(root, leaf));
        let name = grouped.unwrap_or_else(|| {
            if prefix {
                registry.command_groups.prefix_name(root)
            } else {
                root
            }
        });
        let module_id = registry.command_to_module.get(name)?;
        let module = registry.modules.get(module_id)?;
        let definition = module
            .manifest
            .commands
            .iter()
            .find(|command| command.name == name)?;
        if grouped.is_none() {
            if definition.slash_group.is_some() {
                if !prefix || subcommand.is_some() {
                    return None;
                }
            } else if registry.command_groups.is_group(root)
                && !subcommand
                    .is_some_and(|leaf| definition.options.iter().any(|option| option.name == leaf))
            {
                return None;
            }
        }
        Some(LuaCommandRoute {
            module: Arc::clone(module),
            definition: definition.clone(),
        })
    }

    pub(crate) async fn is_prefix_reserved(&self, name: &str) -> bool {
        let registry = self.registry.read().await;
        registry
            .command_to_module
            .contains_key(registry.command_groups.prefix_name(name))
            || registry.command_groups.is_group(name)
    }

    pub async fn module_for_command(&self, command: &str) -> Option<String> {
        self.registry
            .read()
            .await
            .command_to_module
            .get(command)
            .cloned()
    }

    pub async fn modules_for_event(&self, event: &str) -> Vec<String> {
        self.registry
            .read()
            .await
            .event_to_modules
            .get(event)
            .cloned()
            .unwrap_or_default()
    }

    pub async fn manifest(&self, module_id: &str) -> Option<LuaModuleManifest> {
        self.registry
            .read()
            .await
            .modules
            .get(module_id)
            .map(|module| module.manifest.clone())
    }

    pub async fn installer_manifest(&self) -> Option<InstallManifest> {
        self.registry.read().await.installer_manifest.clone()
    }

    pub async fn default_config(&self, module_id: &str) -> serde_json::Value {
        self.registry
            .read()
            .await
            .modules
            .get(module_id)
            .map(|module| module.default_config.clone())
            .unwrap_or_else(|| serde_json::json!({}))
    }

    pub async fn is_module_enabled_in_installer(&self, module_id: &str) -> bool {
        let reg = self.registry.read().await;
        if let Some(installer) = &reg.installer_manifest {
            installer.is_module_enabled(module_id)
        } else {
            true
        }
    }

    pub async fn validate_module_config(
        &self,
        module_id: &str,
        config: &serde_json::Value,
    ) -> Result<(), Vec<String>> {
        let registry = self.registry.read().await;
        let Some(module) = registry.modules.get(module_id) else {
            return Err(vec![format!("Unknown Lua module: {module_id}")]);
        };
        let errors: Vec<String> = module
            .config_validator
            .iter_errors(config)
            .map(|e| {
                let path = e.instance_path().to_string();
                if path.is_empty() {
                    e.to_string()
                } else {
                    format!("{path}: {e}")
                }
            })
            .collect();

        if errors.is_empty() {
            Ok(())
        } else {
            Err(errors)
        }
    }

    pub async fn execute_command(
        &self,
        module_id: &str,
        command: &str,
        context: LuaExecutionContext,
    ) -> Result<Vec<LuaAction>, LuaEngineError> {
        let module = self
            .registry
            .read()
            .await
            .modules
            .get(module_id)
            .cloned()
            .ok_or_else(|| LuaEngineError::UnknownModule(module_id.to_owned()))?;

        if !module
            .manifest
            .commands
            .iter()
            .any(|definition| definition.name == command)
        {
            return Err(LuaEngineError::UnknownCommand {
                module_id: module_id.to_owned(),
                command: command.to_owned(),
            });
        }

        self.execute_loaded_command(module, command, context).await
    }

    pub(crate) async fn execute_routed_command(
        &self,
        route: &LuaCommandRoute,
        context: LuaExecutionContext,
    ) -> Result<Vec<LuaAction>, LuaEngineError> {
        self.execute_loaded_command(Arc::clone(&route.module), &route.definition.name, context)
            .await
    }

    async fn execute_loaded_command(
        &self,
        module: Arc<LoadedModule>,
        command: &str,
        context: LuaExecutionContext,
    ) -> Result<Vec<LuaAction>, LuaEngineError> {
        let guild_permit = if let Some(ref gid) = context.guild_id {
            let sem = self.get_guild_semaphore(gid);
            match tokio::time::timeout(self.command_timeout, sem.acquire_owned()).await {
                Ok(Ok(permit)) => Some(permit),
                Ok(Err(_)) => return Err(LuaEngineError::Busy),
                Err(_) => return Err(LuaEngineError::Timeout),
            }
        } else {
            None
        };

        let global_permit = match tokio::time::timeout(
            self.command_timeout,
            self.execution_slots.clone().acquire_owned(),
        )
        .await
        {
            Ok(Ok(permit)) => permit,
            Ok(Err(_)) => return Err(LuaEngineError::Busy),
            Err(_) => return Err(LuaEngineError::Timeout),
        };

        let current = self.registry.read().await;
        if !current
            .modules
            .get(&module.manifest.id)
            .is_some_and(|active| Arc::ptr_eq(active, &module))
        {
            return Err(LuaEngineError::CommandChanged);
        }
        drop(current);

        let limits = self.limits;
        let command = command.to_owned();
        let module_id = module.manifest.id.clone();
        tokio::task::spawn_blocking(move || {
            let _global_permit = global_permit;
            let _guild_permit = guild_permit;
            execute_handler(
                &module,
                limits,
                "on_command",
                (&command, &context),
                &module_id,
            )
        })
        .await?
    }

    pub async fn execute_event(
        &self,
        module_id: &str,
        event: &str,
        context: LuaEventContext,
    ) -> Result<Vec<LuaAction>, LuaEngineError> {
        let module = self
            .registry
            .read()
            .await
            .modules
            .get(module_id)
            .cloned()
            .ok_or_else(|| LuaEngineError::UnknownModule(module_id.to_owned()))?;

        if !module.manifest.events.iter().any(|name| name == event) {
            return Err(LuaEngineError::UnknownEvent {
                module_id: module_id.to_owned(),
                event: event.to_owned(),
            });
        }

        let guild_permit = if let Some(ref gid) = context.guild_id {
            let sem = self.get_guild_semaphore(gid);
            match sem.try_acquire_owned() {
                Ok(permit) => Some(permit),
                Err(_) => return Err(LuaEngineError::Busy),
            }
        } else {
            None
        };

        let global_permit = match self.execution_slots.clone().try_acquire_owned() {
            Ok(permit) => permit,
            Err(_) => return Err(LuaEngineError::Busy),
        };

        let limits = self.limits;
        let event = event.to_owned();
        let module_id = module_id.to_owned();
        tokio::task::spawn_blocking(move || {
            let _global_permit = global_permit;
            let _guild_permit = guild_permit;
            execute_handler(&module, limits, "on_event", (&event, &context), &module_id)
        })
        .await?
    }
}

fn ensure_confined_path(base_dir: &Path, relative: &Path) -> Result<PathBuf, LuaEngineError> {
    if !relative
        .components()
        .all(|c| matches!(c, Component::Normal(_) | Component::CurDir))
    {
        return Err(LuaEngineError::InvalidModule {
            script: relative.display().to_string(),
            message: "only relative paths without parent traversal are allowed".to_string(),
        });
    }

    let candidate = base_dir.join(relative);
    if candidate.exists() {
        let canonical_base = base_dir
            .canonicalize()
            .map_err(|source| LuaEngineError::Io {
                path: base_dir.to_path_buf(),
                source,
            })?;
        let canonical_candidate =
            candidate
                .canonicalize()
                .map_err(|source| LuaEngineError::Io {
                    path: candidate.clone(),
                    source,
                })?;
        if !canonical_candidate.starts_with(&canonical_base) {
            return Err(LuaEngineError::InvalidModule {
                script: candidate.display().to_string(),
                message: "path escapes the allowed directory".to_string(),
            });
        }
        Ok(canonical_candidate)
    } else {
        Ok(candidate)
    }
}

fn read_install_xml_bounded(path: &Path) -> Result<String, LuaEngineError> {
    use std::io::Read;
    const MAX_INSTALL_XML_BYTES: u64 = 512 * 1024;

    let file = fs::File::open(path).map_err(|source| LuaEngineError::Io {
        path: path.to_path_buf(),
        source,
    })?;

    let mut bytes = Vec::new();
    file.take(MAX_INSTALL_XML_BYTES + 1)
        .read_to_end(&mut bytes)
        .map_err(|source| LuaEngineError::Io {
            path: path.to_path_buf(),
            source,
        })?;

    if bytes.len() as u64 > MAX_INSTALL_XML_BYTES {
        return Err(LuaEngineError::InvalidInstallXml {
            path: path.to_path_buf(),
            message: format!("install.xml exceeds {MAX_INSTALL_XML_BYTES} bytes limit"),
        });
    }

    String::from_utf8(bytes).map_err(|e| LuaEngineError::InvalidInstallXml {
        path: path.to_path_buf(),
        message: format!("install.xml must be valid UTF-8: {e}"),
    })
}

fn read_package_config_bounded(path: &Path, max_bytes: u64) -> Result<String, LuaEngineError> {
    use std::io::Read;
    let file = fs::File::open(path).map_err(|source| LuaEngineError::Io {
        path: path.to_path_buf(),
        source,
    })?;

    let mut bytes = Vec::new();
    file.take(max_bytes + 1)
        .read_to_end(&mut bytes)
        .map_err(|source| LuaEngineError::Io {
            path: path.to_path_buf(),
            source,
        })?;

    if bytes.len() as u64 > max_bytes {
        return Err(LuaEngineError::InvalidConfigSchema {
            script: path.display().to_string(),
            message: format!("default config exceeds {max_bytes} bytes limit"),
        });
    }

    String::from_utf8(bytes).map_err(|e| LuaEngineError::InvalidConfigSchema {
        script: path.display().to_string(),
        message: format!("default config is not valid UTF-8: {e}"),
    })
}

fn read_package_source_bounded(path: &Path, max_bytes: u64) -> Result<String, LuaEngineError> {
    use std::io::Read;
    let file = fs::File::open(path).map_err(|source| LuaEngineError::Io {
        path: path.to_path_buf(),
        source,
    })?;

    let mut bytes = Vec::new();
    file.take(max_bytes + 1)
        .read_to_end(&mut bytes)
        .map_err(|source| LuaEngineError::Io {
            path: path.to_path_buf(),
            source,
        })?;

    if bytes.len() as u64 > max_bytes {
        return Err(LuaEngineError::InvalidModule {
            script: path.display().to_string(),
            message: format!("Lua source exceeds {max_bytes} bytes limit"),
        });
    }

    String::from_utf8(bytes).map_err(|e| LuaEngineError::InvalidModule {
        script: path.display().to_string(),
        message: format!("Lua source is not valid UTF-8: {e}"),
    })
}

fn build_registry(scripts_dir: &Path, limits: LuaLimits) -> Result<Registry, LuaEngineError> {
    let mut total_registry_bytes: u64 = 0;
    let install_xml_path = scripts_dir.join("install.xml");
    let installer_manifest = if install_xml_path.is_file() {
        let content = read_install_xml_bounded(&install_xml_path)?;
        total_registry_bytes += content.len() as u64;
        let manifest =
            InstallManifest::parse(&content).map_err(|err| LuaEngineError::InvalidInstallXml {
                path: install_xml_path.clone(),
                message: err.to_string(),
            })?;
        Some(manifest)
    } else {
        None
    };

    let mut registry = Registry {
        installer_manifest: installer_manifest.clone(),
        ..Default::default()
    };

    let candidate_paths: Vec<(PathBuf, Option<InstallModuleEntry>, serde_json::Value)> =
        if let Some(ref installer) = installer_manifest {
            let mut items = Vec::new();
            for module_entry in &installer.modules {
                if !module_entry.enabled {
                    tracing::info!(
                        module_id = %module_entry.id,
                        "skipping module disabled in install.xml"
                    );
                    continue;
                }

                if !module_entry
                    .folder
                    .components()
                    .all(|c| matches!(c, Component::Normal(_) | Component::CurDir))
                {
                    return Err(LuaEngineError::InvalidModule {
                        script: module_entry.folder.display().to_string(),
                        message: "only relative folder paths without parent traversal are allowed"
                            .to_string(),
                    });
                }
                if !module_entry
                    .entry
                    .components()
                    .all(|c| matches!(c, Component::Normal(_) | Component::CurDir))
                {
                    return Err(LuaEngineError::InvalidModule {
                        script: module_entry.entry.display().to_string(),
                        message: "only relative entry paths without parent traversal are allowed"
                            .to_string(),
                    });
                }
                if let Some(ref cfg_rel) = module_entry.config
                    && !cfg_rel
                        .components()
                        .all(|c| matches!(c, Component::Normal(_) | Component::CurDir))
                {
                    return Err(LuaEngineError::InvalidModule {
                        script: cfg_rel.display().to_string(),
                        message: "only relative config paths without parent traversal are allowed"
                            .to_string(),
                    });
                }

                let folder_dir = scripts_dir.join(&module_entry.folder);
                if folder_dir.exists() {
                    let canonical_scripts =
                        scripts_dir
                            .canonicalize()
                            .map_err(|source| LuaEngineError::Io {
                                path: scripts_dir.to_path_buf(),
                                source,
                            })?;
                    let canonical_folder =
                        folder_dir
                            .canonicalize()
                            .map_err(|source| LuaEngineError::Io {
                                path: folder_dir.clone(),
                                source,
                            })?;
                    if !canonical_folder.starts_with(&canonical_scripts) {
                        return Err(LuaEngineError::InvalidModule {
                            script: folder_dir.display().to_string(),
                            message: "module folder escapes the scripts directory".to_string(),
                        });
                    }
                }

                let primary = folder_dir.join(&module_entry.entry);
                let fallback_module = folder_dir.join("module.lua");
                let fallback_named = folder_dir.join(format!("{}.lua", module_entry.id));
                let flat_fallback = scripts_dir.join(format!("{}.lua", module_entry.id));

                let path = if primary.is_file() {
                    ensure_confined_path(&folder_dir, &module_entry.entry)?
                } else if fallback_module.is_file() {
                    ensure_confined_path(&folder_dir, Path::new("module.lua"))?
                } else if fallback_named.is_file() {
                    ensure_confined_path(
                        &folder_dir,
                        Path::new(&format!("{}.lua", module_entry.id)),
                    )?
                } else if flat_fallback.is_file() {
                    ensure_confined_path(
                        scripts_dir,
                        Path::new(&format!("{}.lua", module_entry.id)),
                    )?
                } else {
                    return Err(LuaEngineError::InvalidModule {
                        script: primary.display().to_string(),
                        message: format!("module entry file not found for '{}'", module_entry.id),
                    });
                };

                let config_rel = module_entry
                    .config
                    .as_deref()
                    .unwrap_or_else(|| Path::new("config.json"));

                let config_candidate = folder_dir.join(config_rel);
                let default_config = if config_candidate.is_file() {
                    let canonical_config = ensure_confined_path(&folder_dir, config_rel)?;
                    let text =
                        read_package_config_bounded(&canonical_config, MAX_DEFAULT_CONFIG_BYTES)?;
                    total_registry_bytes += text.len() as u64;
                    if total_registry_bytes > MAX_REGISTRY_SOURCE_BYTES {
                        return Err(LuaEngineError::InvalidConfigSchema {
                            script: canonical_config.display().to_string(),
                            message: format!(
                                "total registry source and configuration size exceeds {MAX_REGISTRY_SOURCE_BYTES} bytes limit"
                            ),
                        });
                    }
                    serde_json::from_str(&text).map_err(|err| {
                        LuaEngineError::InvalidConfigSchema {
                            script: canonical_config.display().to_string(),
                            message: format!("invalid JSON syntax: {err}"),
                        }
                    })?
                } else {
                    serde_json::json!({})
                };

                items.push((path, Some(module_entry.clone()), default_config));
            }
            items
        } else {
            let canonical_root =
                scripts_dir
                    .canonicalize()
                    .map_err(|source| LuaEngineError::Io {
                        path: scripts_dir.to_path_buf(),
                        source,
                    })?;
            let mut paths = Vec::new();
            let mut visited = HashSet::new();
            collect_lua_files(
                &canonical_root,
                &canonical_root,
                &mut paths,
                &mut visited,
                0,
            )?;
            paths.sort();
            let mut items = Vec::new();
            for p in paths {
                let config_path = p.parent().map(|dir| dir.join("config.json"));
                let default_config = if let Some(cfg) = config_path {
                    if cfg.is_file() {
                        let cfg_meta =
                            fs::symlink_metadata(&cfg).map_err(|source| LuaEngineError::Io {
                                path: cfg.clone(),
                                source,
                            })?;
                        if cfg_meta.file_type().is_symlink() {
                            return Err(LuaEngineError::InvalidModule {
                                script: cfg.display().to_string(),
                                message: "symlinks are forbidden during legacy Lua discovery"
                                    .into(),
                            });
                        }
                        let parent_dir = p.parent().unwrap_or(&canonical_root);
                        let canonical_config =
                            ensure_confined_path(parent_dir, Path::new("config.json"))?;
                        if !canonical_config.starts_with(&canonical_root) {
                            return Err(LuaEngineError::InvalidModule {
                                script: canonical_config.display().to_string(),
                                message: "config path escapes allowed scripts root".into(),
                            });
                        }
                        let text = read_package_config_bounded(
                            &canonical_config,
                            MAX_DEFAULT_CONFIG_BYTES,
                        )?;
                        total_registry_bytes += text.len() as u64;
                        if total_registry_bytes > MAX_REGISTRY_SOURCE_BYTES {
                            return Err(LuaEngineError::InvalidConfigSchema {
                                script: canonical_config.display().to_string(),
                                message: format!(
                                    "total registry source and configuration size exceeds {MAX_REGISTRY_SOURCE_BYTES} bytes limit"
                                ),
                            });
                        }
                        serde_json::from_str(&text).map_err(|err| {
                            LuaEngineError::InvalidConfigSchema {
                                script: canonical_config.display().to_string(),
                                message: format!("invalid JSON syntax: {err}"),
                            }
                        })?
                    } else {
                        serde_json::json!({})
                    }
                } else {
                    serde_json::json!({})
                };
                items.push((p, None, default_config));
            }
            items
        };

    for (path, installer_entry, default_config) in candidate_paths {
        let source = read_package_source_bounded(&path, MAX_MODULE_SOURCE_BYTES)?;
        total_registry_bytes += source.len() as u64;
        if total_registry_bytes > MAX_REGISTRY_SOURCE_BYTES {
            return Err(LuaEngineError::InvalidModule {
                script: path.display().to_string(),
                message: format!(
                    "total registry source and configuration size exceeds {MAX_REGISTRY_SOURCE_BYTES} bytes limit"
                ),
            });
        }
        let display_name = path.display().to_string();
        let mut manifest = inspect_manifest(&source, &display_name, limits)?;
        validate_manifest(&manifest, &display_name)?;

        if let Some(ref entry) = installer_entry {
            if entry.id != manifest.id {
                return Err(LuaEngineError::InvalidModule {
                    script: display_name.clone(),
                    message: format!(
                        "install.xml module id '{}' differs from Lua manifest id '{}'",
                        entry.id, manifest.id
                    ),
                });
            }
            if manifest.author.is_none() {
                manifest.author = entry.author.clone();
            }
            if manifest.folder.is_none() {
                manifest.folder = Some(entry.folder.display().to_string());
            }
        }

        if registry.modules.contains_key(&manifest.id) {
            return Err(LuaEngineError::DuplicateModule(manifest.id));
        }

        for command in &manifest.commands {
            if registry
                .command_to_module
                .insert(command.name.clone(), manifest.id.clone())
                .is_some()
            {
                return Err(LuaEngineError::DuplicateCommand(command.name.clone()));
            }
        }

        for event in &manifest.events {
            registry
                .event_to_modules
                .entry(event.clone())
                .or_default()
                .push(manifest.id.clone());
        }

        let config_validator =
            jsonschema::validator_for(&manifest.config_schema).map_err(|error| {
                LuaEngineError::InvalidConfigSchema {
                    script: display_name.clone(),
                    message: error.to_string(),
                }
            })?;

        let errors: Vec<String> = config_validator
            .iter_errors(&default_config)
            .map(|error| format!("{}: {error}", error.instance_path()))
            .collect();
        if !errors.is_empty() {
            return Err(LuaEngineError::InvalidModule {
                script: display_name.clone(),
                message: format!("invalid bundled config: {}", errors.join("; ")),
            });
        }

        registry.modules.insert(
            manifest.id.clone(),
            Arc::new(LoadedModule {
                manifest,
                source: Arc::from(source),
                display_name: Arc::from(display_name),
                config_validator: Arc::new(config_validator),
                default_config,
                installer_entry,
            }),
        );
    }

    if registry.modules.is_empty() {
        return Err(LuaEngineError::InvalidModule {
            script: scripts_dir.display().to_string(),
            message: "no .lua modules were found".to_owned(),
        });
    }
    registry.command_groups = CommandGroups::build(
        registry
            .modules
            .values()
            .flat_map(|module| &module.manifest.commands),
        MAX_LUA_COMMANDS,
    )
    .map_err(|message| LuaEngineError::InvalidModule {
        script: scripts_dir.display().to_string(),
        message,
    })?;

    Ok(registry)
}

fn collect_lua_files(
    canonical_root: &Path,
    current_dir: &Path,
    output: &mut Vec<PathBuf>,
    visited: &mut HashSet<PathBuf>,
    depth: usize,
) -> Result<(), LuaEngineError> {
    if depth > MAX_DISCOVERY_DEPTH {
        return Err(LuaEngineError::InvalidModule {
            script: current_dir.display().to_string(),
            message: format!("directory traversal depth exceeded limit of {MAX_DISCOVERY_DEPTH}"),
        });
    }

    let canonical_current = current_dir
        .canonicalize()
        .map_err(|source| LuaEngineError::Io {
            path: current_dir.to_path_buf(),
            source,
        })?;

    if !canonical_current.starts_with(canonical_root) {
        return Err(LuaEngineError::InvalidModule {
            script: current_dir.display().to_string(),
            message: "directory escapes allowed scripts root".into(),
        });
    }

    if !visited.insert(canonical_current) {
        return Err(LuaEngineError::InvalidModule {
            script: current_dir.display().to_string(),
            message: "cyclic directory symlink or reference detected".into(),
        });
    }

    let entries = fs::read_dir(current_dir).map_err(|source| LuaEngineError::Io {
        path: current_dir.to_path_buf(),
        source,
    })?;

    for entry in entries {
        let entry = entry.map_err(|source| LuaEngineError::Io {
            path: current_dir.to_path_buf(),
            source,
        })?;
        let entry_path = entry.path();
        let file_type = entry.file_type().map_err(|source| LuaEngineError::Io {
            path: entry_path.clone(),
            source,
        })?;

        if file_type.is_symlink() {
            return Err(LuaEngineError::InvalidModule {
                script: entry_path.display().to_string(),
                message: "symlinks are forbidden during legacy Lua discovery".into(),
            });
        }

        if file_type.is_dir() {
            collect_lua_files(canonical_root, &entry_path, output, visited, depth + 1)?;
        } else if file_type.is_file()
            && entry_path
                .extension()
                .is_some_and(|extension| extension == "lua")
        {
            if output.len() >= MAX_DISCOVERY_FILES {
                return Err(LuaEngineError::InvalidModule {
                    script: entry_path.display().to_string(),
                    message: format!(
                        "exceeded maximum legacy script limit of {MAX_DISCOVERY_FILES}"
                    ),
                });
            }
            let canonical_file =
                entry_path
                    .canonicalize()
                    .map_err(|source| LuaEngineError::Io {
                        path: entry_path.clone(),
                        source,
                    })?;
            if !canonical_file.starts_with(canonical_root) {
                return Err(LuaEngineError::InvalidModule {
                    script: entry_path.display().to_string(),
                    message: "script file escapes allowed scripts root".into(),
                });
            }
            output.push(entry_path);
        }
    }

    Ok(())
}

fn inspect_manifest(
    source: &str,
    display_name: &str,
    limits: LuaLimits,
) -> Result<LuaModuleManifest, LuaEngineError> {
    if source.as_bytes().starts_with(b"\x1b") {
        return Err(LuaEngineError::InvalidModule {
            script: display_name.to_owned(),
            message: "precompiled Lua bytecode is not permitted".to_owned(),
        });
    }

    let lua = sandboxed_lua(limits).map_err(|source| LuaEngineError::Runtime {
        script: display_name.to_owned(),
        source,
    })?;
    let module: Table = lua
        .load(source)
        .set_name(display_name)
        .eval()
        .map_err(|source| LuaEngineError::Runtime {
            script: display_name.to_owned(),
            source,
        })?;
    let manifest_value: Value =
        module
            .get("manifest")
            .map_err(|source| LuaEngineError::Runtime {
                script: display_name.to_owned(),
                source,
            })?;

    preflight_value_complexity(
        &manifest_value,
        display_name,
        display_name,
        MANIFEST_COMPLEXITY,
    )?;
    lua.from_value(manifest_value)
        .map_err(|source| LuaEngineError::Runtime {
            script: display_name.to_owned(),
            source,
        })
}

fn json_to_lua(lua: &Lua, value: serde_json::Value) -> Result<Value, MluaError> {
    match value {
        serde_json::Value::Null => Ok(Value::Nil),
        serde_json::Value::Bool(b) => Ok(Value::Boolean(b)),
        serde_json::Value::Number(n) => {
            if let Some(i) = n.as_i64() {
                Ok(Value::Integer(i))
            } else if let Some(f) = n.as_f64() {
                Ok(Value::Number(f))
            } else {
                Ok(Value::Nil)
            }
        }
        serde_json::Value::String(s) => Ok(Value::String(lua.create_string(&s)?)),
        serde_json::Value::Array(arr) => {
            let table = lua.create_table()?;
            for (idx, item) in arr.into_iter().enumerate() {
                table.raw_set(idx + 1, json_to_lua(lua, item)?)?;
            }
            Ok(Value::Table(table))
        }
        serde_json::Value::Object(map) => {
            let table = lua.create_table()?;
            for (key, val) in map {
                if !val.is_null() {
                    table.set(key, json_to_lua(lua, val)?)?;
                }
            }
            Ok(Value::Table(table))
        }
    }
}

fn execute_handler<T: serde::Serialize>(
    module: &LoadedModule,
    limits: LuaLimits,
    handler_name: &str,
    arguments: (&str, &T),
    module_id: &str,
) -> Result<Vec<LuaAction>, LuaEngineError> {
    if module.source.as_bytes().starts_with(b"\x1b") {
        return Err(LuaEngineError::InvalidModule {
            script: module.display_name.to_string(),
            message: "precompiled Lua bytecode is not permitted".to_owned(),
        });
    }

    let lua = sandboxed_lua(limits).map_err(|source| LuaEngineError::Runtime {
        script: module.display_name.to_string(),
        source,
    })?;
    let module_table: Table = lua
        .load(module.source.as_ref())
        .set_name(module.display_name.as_ref())
        .eval()
        .map_err(|source| LuaEngineError::Runtime {
            script: module.display_name.to_string(),
            source,
        })?;
    let handler: Function =
        module_table
            .get(handler_name)
            .map_err(|source| LuaEngineError::Runtime {
                script: module.display_name.to_string(),
                source,
            })?;

    let json_arg = serde_json::to_value(arguments.1).map_err(|err| LuaEngineError::Runtime {
        script: module.display_name.to_string(),
        source: MluaError::external(err),
    })?;
    let context = json_to_lua(&lua, json_arg).map_err(|source| LuaEngineError::Runtime {
        script: module.display_name.to_string(),
        source,
    })?;
    let output: Value =
        handler
            .call((arguments.0, context))
            .map_err(|source| LuaEngineError::Runtime {
                script: module.display_name.to_string(),
                source,
            })?;

    decode_and_validate_actions(&lua, output, module_id, module.display_name.as_ref())
}

fn decode_and_validate_actions(
    lua: &Lua,
    output: Value,
    module_id: &str,
    display_name: &str,
) -> Result<Vec<LuaAction>, LuaEngineError> {
    let table = match output {
        Value::Table(table) => table,
        other => {
            // Propagate canonical mlua FromLuaConversionError as Runtime error if output is not a table
            let _: Vec<LuaAction> =
                lua.from_value(other)
                    .map_err(|source| LuaEngineError::Runtime {
                        script: display_name.to_string(),
                        source,
                    })?;
            return Ok(Vec::new());
        }
    };

    // Fast preflight length check (O(1)) for regular sequential Lua arrays
    let raw_len = table.raw_len();
    if raw_len > MAX_ACTIONS_PER_EXECUTION {
        return Err(LuaEngineError::InvalidModule {
            script: module_id.to_owned(),
            message: format!(
                "a script returned {raw_len} actions; the limit is {MAX_ACTIONS_PER_EXECUTION}"
            ),
        });
    }

    // Bounded inspection of table keys and shape before any serde deserialization.
    // This rejects sparse arrays, maps, non-integer keys, out-of-bounds keys,
    // and excess pairs beyond MAX_ACTIONS_PER_EXECUTION without deserializing items.
    let mut pair_count = 0usize;
    let mut seen = [false; MAX_ACTIONS_PER_EXECUTION + 1];
    let mut max_idx = 0usize;

    for pair in table.pairs::<Value, Value>() {
        let (key, _val) = pair.map_err(|source| LuaEngineError::Runtime {
            script: display_name.to_string(),
            source,
        })?;

        pair_count += 1;
        if pair_count > MAX_ACTIONS_PER_EXECUTION {
            return Err(LuaEngineError::InvalidModule {
                script: module_id.to_owned(),
                message: format!(
                    "a script returned more than {MAX_ACTIONS_PER_EXECUTION} actions; the limit is {MAX_ACTIONS_PER_EXECUTION}"
                ),
            });
        }

        let idx = match key {
            Value::Integer(i) => i,
            Value::Number(n) if n.fract() == 0.0 => n as i64,
            _ => {
                return Err(LuaEngineError::InvalidModule {
                    script: module_id.to_owned(),
                    message: "a script returned an action array with non-integer keys; expected a sequential array of actions".to_owned(),
                });
            }
        };

        if idx < 1 {
            return Err(LuaEngineError::InvalidModule {
                script: module_id.to_owned(),
                message: format!("a script returned an action array with non-positive index {idx}"),
            });
        }

        if idx > MAX_ACTIONS_PER_EXECUTION as i64 {
            return Err(LuaEngineError::InvalidModule {
                script: module_id.to_owned(),
                message: format!(
                    "a script returned an action array with out-of-bounds index {idx}; the limit is {MAX_ACTIONS_PER_EXECUTION}"
                ),
            });
        }

        let u_idx = idx as usize;
        if seen[u_idx] {
            return Err(LuaEngineError::InvalidModule {
                script: module_id.to_owned(),
                message: format!("a script returned duplicate array index {idx}"),
            });
        }
        seen[u_idx] = true;
        if u_idx > max_idx {
            max_idx = u_idx;
        }
    }

    if pair_count != max_idx {
        return Err(LuaEngineError::InvalidModule {
            script: module_id.to_owned(),
            message: "a script returned a sparse array with missing elements; expected a sequential array of actions".to_owned(),
        });
    }

    for (i, &is_seen) in seen.iter().enumerate().take(max_idx + 1).skip(1) {
        if !is_seen {
            return Err(LuaEngineError::InvalidModule {
                script: module_id.to_owned(),
                message: format!(
                    "a script returned a sparse array missing index {i}; expected a sequential array of actions"
                ),
            });
        }
    }

    // Bounded decoder: deserialize each element individually up to max_idx (<= MAX_ACTIONS_PER_EXECUTION)
    // and validate immediately to fail early without deserializing further items.
    let mut actions = Vec::with_capacity(max_idx);
    for i in 1..=max_idx {
        let raw_val: Value = table
            .raw_get(i as i64)
            .map_err(|source| LuaEngineError::Runtime {
                script: display_name.to_string(),
                source,
            })?;

        // Preflight complexity guard: inspect raw action table before invoking serde/from_value
        preflight_value_complexity(&raw_val, module_id, display_name, ACTION_COMPLEXITY)?;

        let action: LuaAction =
            lua.from_value(raw_val)
                .map_err(|source| LuaEngineError::Runtime {
                    script: display_name.to_string(),
                    source,
                })?;
        action
            .validate()
            .map_err(|message| LuaEngineError::InvalidModule {
                script: module_id.to_owned(),
                message,
            })?;
        actions.push(action);
    }

    Ok(actions)
}

#[derive(Clone, Copy)]
struct ValueComplexityLimits {
    kind: &'static str,
    depth: usize,
    nodes: usize,
    string_bytes: usize,
}

const ACTION_COMPLEXITY: ValueComplexityLimits = ValueComplexityLimits {
    kind: "action payload",
    depth: 16,
    nodes: 512,
    string_bytes: 32_768,
};

const MANIFEST_COMPLEXITY: ValueComplexityLimits = ValueComplexityLimits {
    kind: "manifest",
    depth: 32,
    nodes: 16_384,
    string_bytes: 128 * 1024,
};

struct ValueComplexityBudget<'a> {
    limits: ValueComplexityLimits,
    remaining_nodes: usize,
    remaining_string_bytes: usize,
    script: &'a str,
    display_name: &'a str,
}

fn preflight_value_complexity(
    value: &Value,
    script: &str,
    display_name: &str,
    limits: ValueComplexityLimits,
) -> Result<(), LuaEngineError> {
    let mut budget = ValueComplexityBudget {
        limits,
        remaining_nodes: limits.nodes,
        remaining_string_bytes: limits.string_bytes,
        script,
        display_name,
    };
    budget.inspect(value, 0)
}

impl ValueComplexityBudget<'_> {
    fn invalid(&self, detail: String) -> LuaEngineError {
        LuaEngineError::InvalidModule {
            script: self.script.to_owned(),
            message: format!("{} {detail}", self.limits.kind),
        }
    }

    fn inspect(&mut self, value: &Value, depth: usize) -> Result<(), LuaEngineError> {
        if depth > self.limits.depth {
            return Err(self.invalid(format!(
                "nesting depth exceeded limit of {}",
                self.limits.depth
            )));
        }
        if self.remaining_nodes == 0 {
            return Err(self.invalid(format!(
                "complexity exceeded budget of {} nodes",
                self.limits.nodes
            )));
        }
        self.remaining_nodes -= 1;

        match value {
            Value::Table(table) => {
                // Raw pairs ignore __pairs. Visit every occurrence, even if the same
                // table was already visited through another key. Depth also caps cycles.
                for pair in table.pairs::<Value, Value>() {
                    let (key, value) = pair.map_err(|source| LuaEngineError::Runtime {
                        script: self.display_name.to_owned(),
                        source,
                    })?;
                    self.inspect(&key, depth + 1)?;
                    self.inspect(&value, depth + 1)?;
                }
            }
            Value::String(value) => {
                let bytes = value.as_bytes().len();
                if bytes > self.remaining_string_bytes {
                    return Err(self.invalid(format!(
                        "string content exceeded limit of {} bytes",
                        self.limits.string_bytes
                    )));
                }
                self.remaining_string_bytes -= bytes;
            }
            _ => {}
        }
        Ok(())
    }
}

pub const MAX_I18N_ARGS: usize = 32;
pub const MAX_I18N_KEY_BYTES: usize = 256;
pub const MAX_I18N_LOCALE_BYTES: usize = 32;
pub const MAX_I18N_VALUE_BYTES: usize = 2048;
pub const MAX_I18N_TOTAL_ARG_BYTES: usize = 8192;
pub const MAX_I18N_OUTPUT_BYTES: usize = 4096;

fn sandboxed_lua(limits: LuaLimits) -> mlua::Result<Lua> {
    let lua = Lua::new_with(StdLib::ALL_SAFE, LuaOptions::default())?;
    lua.set_memory_limit(limits.memory_bytes)?;

    let globals = lua.globals();
    for denied in [
        "collectgarbage",
        "coroutine",
        "debug",
        "dofile",
        "io",
        "load",
        "loadfile",
        "os",
        "package",
        "pcall",
        "print",
        "require",
        "warn",
        "xpcall",
    ] {
        globals.set(denied, Value::Nil)?;
    }

    let api = lua.create_table()?;
    api.set("api_version", 1)?;
    api.set(
        "escape_mentions",
        lua.create_function(|_, input: String| Ok(super::host_actions::escape_mentions(&input)))?,
    )?;
    api.set(
        "truncate",
        lua.create_function(|_, (input, max_chars): (String, usize)| {
            Ok(input.chars().take(max_chars).collect::<String>())
        })?,
    )?;
    api.set(
        "unix_time",
        lua.create_function(|_, ()| {
            use std::time::{SystemTime, UNIX_EPOCH};
            let seconds = SystemTime::now()
                .duration_since(UNIX_EPOCH)
                .map_err(MluaError::external)?
                .as_secs();
            Ok(seconds)
        })?,
    )?;
    api.set(
        "t",
        lua.create_function(
            |_, (key, arg2, arg3): (String, Option<Value>, Option<Value>)| {
                if key.len() > MAX_I18N_KEY_BYTES {
                    return Err(MluaError::runtime(format!(
                        "translation key too long: {} bytes (max {})",
                        key.len(),
                        MAX_I18N_KEY_BYTES
                    )));
                }

                let mut locale = "en".to_owned();
                let mut args_map: HashMap<String, String> = HashMap::new();
                let mut total_arg_bytes = 0usize;

                let parse_arg = |val: Value,
                                     loc: &mut String,
                                     map: &mut HashMap<String, String>,
                                     total_bytes: &mut usize|
                 -> mlua::Result<()> {
                    match val {
                        Value::String(s) => {
                            let str_val = s.to_str()?;
                            if str_val.len() > MAX_I18N_LOCALE_BYTES {
                                return Err(MluaError::runtime(format!(
                                    "translation locale too long: {} bytes (max {})",
                                    str_val.len(),
                                    MAX_I18N_LOCALE_BYTES
                                )));
                            }
                            *loc = str_val.to_owned();
                        }
                        Value::Table(tbl) => {
                            if let Ok(l) = tbl.get::<String>("locale") {
                                if l.len() > MAX_I18N_LOCALE_BYTES {
                                    return Err(MluaError::runtime(format!(
                                        "translation locale too long: {} bytes (max {})",
                                        l.len(),
                                        MAX_I18N_LOCALE_BYTES
                                    )));
                                }
                                *loc = l;
                            }
                            for pair in tbl.pairs::<Value, Value>() {
                                let (k, v) = pair?;
                                if let Value::String(k_str_val) = k {
                                    let k_str = k_str_val.to_str()?;
                                    if k_str == "locale" {
                                        continue;
                                    }
                                    if k_str.len() > MAX_I18N_KEY_BYTES {
                                        return Err(MluaError::runtime(format!(
                                            "translation argument key too long: {} bytes (max {})",
                                            k_str.len(),
                                            MAX_I18N_KEY_BYTES
                                        )));
                                    }
                                    let val_str = match v {
                                        Value::String(s) => {
                                            let s_str = s.to_str()?;
                                            if s_str.len() > MAX_I18N_VALUE_BYTES {
                                                return Err(MluaError::runtime(format!(
                                                    "translation argument value too long: {} bytes (max {})",
                                                    s_str.len(),
                                                    MAX_I18N_VALUE_BYTES
                                                )));
                                            }
                                            s_str.to_owned()
                                        }
                                        Value::Integer(i) => i.to_string(),
                                        Value::Number(n) => n.to_string(),
                                        Value::Boolean(b) => b.to_string(),
                                        _ => String::new(),
                                    };

                                    let key_slice = &k_str[..];
                                    if !map.contains_key(key_slice) {
                                        if map.len() >= MAX_I18N_ARGS {
                                            return Err(MluaError::runtime(format!(
                                                "too many translation arguments: max {MAX_I18N_ARGS}"
                                            )));
                                        }
                                        *total_bytes = total_bytes
                                            .saturating_add(k_str.len())
                                            .saturating_add(val_str.len());
                                    } else {
                                        let old_len =
                                            map.get(key_slice).map(|s| s.len()).unwrap_or(0);
                                        *total_bytes = total_bytes
                                            .saturating_sub(old_len)
                                            .saturating_add(val_str.len());
                                    }

                                    if *total_bytes > MAX_I18N_TOTAL_ARG_BYTES {
                                        return Err(MluaError::runtime(format!(
                                            "total translation arguments budget exceeded: max {MAX_I18N_TOTAL_ARG_BYTES} bytes"
                                        )));
                                    }

                                    map.insert(k_str.to_owned(), val_str);
                                }
                            }
                        }
                        _ => {}
                    }
                    Ok(())
                };

                if let Some(a2) = arg2 {
                    parse_arg(a2, &mut locale, &mut args_map, &mut total_arg_bytes)?;
                }
                if let Some(a3) = arg3 {
                    parse_arg(a3, &mut locale, &mut args_map, &mut total_arg_bytes)?;
                }

                let rendered = if args_map.is_empty() {
                    crate::translations::t(&locale, &key)
                } else {
                    crate::translations::t_map(&locale, &key, &args_map)
                };

                if rendered.len() > MAX_I18N_OUTPUT_BYTES {
                    return Err(MluaError::runtime(format!(
                        "translated text too long: {} bytes (max {})",
                        rendered.len(),
                        MAX_I18N_OUTPUT_BYTES
                    )));
                }

                Ok(rendered)
            },
        )?,
    )?;
    api.set("translate", api.get::<Value>("t")?)?;
    globals.set("t", api.get::<Value>("t")?)?;
    globals.set("rustybot", api.clone())?;
    globals.set("zuckerbot", api)?;

    let remaining = AtomicI64::new(limits.instruction_limit);
    let decrement = i64::from(limits.hook_granularity);
    lua.set_global_hook(
        HookTriggers::new().every_nth_instruction(limits.hook_granularity),
        move |_, _| {
            if remaining.fetch_sub(decrement, Ordering::Relaxed) <= decrement {
                Err(MluaError::runtime("Lua instruction limit exceeded"))
            } else {
                Ok(VmState::Continue)
            }
        },
    )?;

    Ok(lua)
}

fn validate_manifest(
    manifest: &LuaModuleManifest,
    display_name: &str,
) -> Result<(), LuaEngineError> {
    validate_identifier(&manifest.id, 64, "module id", display_name)?;
    if manifest.name.trim().is_empty() || manifest.name.chars().count() > 64 {
        return invalid(display_name, "module name must contain 1 to 64 characters");
    }
    if manifest.description.trim().is_empty() || manifest.description.chars().count() > 200 {
        return invalid(
            display_name,
            "module description must contain 1 to 200 characters",
        );
    }
    if manifest.category.trim().is_empty() || manifest.category.chars().count() > 32 {
        return invalid(
            display_name,
            "module category must contain 1 to 32 characters",
        );
    }

    for command in &manifest.commands {
        validate_identifier(&command.name, 32, "command name", display_name)?;
        if let Some(group) = &command.slash_group {
            validate_identifier(group, 32, "slash group", display_name)?;
        }
        if let Some(leaf) = &command.slash_subcommand {
            validate_identifier(leaf, 32, "slash subcommand", display_name)?;
        }
        if command.prefix_aliases.len() > MAX_OPTIONS_PER_LEVEL {
            return invalid(
                display_name,
                "a command cannot define more than 25 prefix aliases",
            );
        }
        for alias in &command.prefix_aliases {
            validate_identifier(alias, 32, "prefix alias", display_name)?;
        }
        let description_length = command.description.chars().count();
        if !(1..=100).contains(&description_length) {
            return invalid(
                display_name,
                "command descriptions must contain 1 to 100 characters",
            );
        }
        command
            .validate_contexts()
            .map_err(|message| LuaEngineError::InvalidModule {
                script: display_name.to_owned(),
                message,
            })?;
        validate_options(&command.options, display_name)?;
    }

    for event in &manifest.events {
        validate_identifier(event, 64, "event name", display_name)?;
    }

    Ok(())
}

fn validate_options(
    options: &[LuaCommandOption],
    display_name: &str,
) -> Result<(), LuaEngineError> {
    if options.len() > MAX_OPTIONS_PER_LEVEL {
        return invalid(
            display_name,
            "a command or subcommand cannot define more than 25 options",
        );
    }

    for option in options {
        validate_identifier(&option.name, 32, "option name", display_name)?;
        let description_length = option.description.chars().count();
        if !(1..=100).contains(&description_length) {
            return invalid(
                display_name,
                "option descriptions must contain 1 to 100 characters",
            );
        }
        if option.choices.len() > 25 {
            return invalid(display_name, "an option cannot define more than 25 choices");
        }
        if matches!(
            option.kind,
            LuaOptionKind::Subcommand | LuaOptionKind::SubcommandGroup
        ) {
            validate_options(&option.options, display_name)?;
        } else if !option.options.is_empty() {
            return invalid(
                display_name,
                "only subcommands and subcommand groups can contain nested options",
            );
        }
    }

    Ok(())
}

fn validate_identifier(
    value: &str,
    max_len: usize,
    label: &str,
    display_name: &str,
) -> Result<(), LuaEngineError> {
    let length = value.len();
    let valid = (1..=max_len).contains(&length)
        && value.bytes().all(|byte| {
            byte.is_ascii_lowercase() || byte.is_ascii_digit() || matches!(byte, b'_' | b'-')
        });

    if valid {
        Ok(())
    } else {
        invalid(
            display_name,
            &format!(
                "{label} {value:?} must use 1 to {max_len} lowercase ASCII letters, digits, '_' or '-'"
            ),
        )
    }
}

fn invalid<T>(script: &str, message: &str) -> Result<T, LuaEngineError> {
    Err(LuaEngineError::InvalidModule {
        script: script.to_owned(),
        message: message.to_owned(),
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn manifest_budget_counts_alias_occurrences_and_string_keys() {
        let lua = Lua::new();
        let leaf = lua.create_table().unwrap();
        leaf.raw_set("field", "abc").unwrap();
        let root = lua.create_table().unwrap();
        root.raw_set("left", leaf.clone()).unwrap();
        root.raw_set("right", leaf).unwrap();
        let value = Value::Table(root);
        let exact = ValueComplexityLimits {
            kind: "manifest",
            depth: 2,
            nodes: 9,
            string_bytes: 25,
        };
        preflight_value_complexity(&value, "fixture", "fixture", exact).unwrap();
        for (limits, expected) in [
            (ValueComplexityLimits { depth: 1, ..exact }, "nesting depth"),
            (ValueComplexityLimits { nodes: 8, ..exact }, "complexity"),
            (
                ValueComplexityLimits {
                    string_bytes: 24,
                    ..exact
                },
                "string content",
            ),
        ] {
            let result = preflight_value_complexity(&value, "fixture", "fixture", limits);
            assert!(
                matches!(result, Err(LuaEngineError::InvalidModule { message, .. })
                if message.contains(expected))
            );
        }
    }

    #[tokio::test]
    async fn manifest_over_budget_is_rejected_at_startup_and_reload() {
        let directory = tempfile::tempdir().unwrap();
        let file = directory.path().join("budget.lua");
        let fixture = r#"
          return {
            manifest = {
              id = "budget", name = "Budget", version = "1.0.0",
              description = DESCRIPTION, category = "test",
              commands = {{name = "budget", description = "Verify registry"}}
            },
            on_command = function() return {{type = "reply", content = "ready"}} end
          }
        "#;
        let limits = LuaLimits {
            memory_bytes: 4 * 1024 * 1024,
            instruction_limit: 100_000,
            hook_granularity: 1000,
        };
        let good = fixture.replace("DESCRIPTION", "'Budget test'");
        fs::write(&file, &good).unwrap();
        let engine = LuaEngine::load(directory.path(), limits).unwrap();
        let original = engine.command_route("budget", None, false).await.unwrap();
        fs::write(
            &file,
            fixture.replace(
                "DESCRIPTION",
                &format!("string.rep('x', {})", MANIFEST_COMPLEXITY.string_bytes + 1),
            ),
        )
        .unwrap();
        for result in [
            LuaEngine::load(directory.path(), limits).map(|_| ()),
            engine.reload().await.map(|_| ()),
        ] {
            assert!(
                matches!(result, Err(LuaEngineError::InvalidModule { message, .. })
                if message.contains("manifest string content"))
            );
        }
        let current = engine.command_route("budget", None, false).await.unwrap();
        assert!(Arc::ptr_eq(&original.module, &current.module));
        let context = LuaExecutionContext {
            guild_id: None,
            channel_id: "42".to_owned(),
            user_id: "43".to_owned(),
            user_name: "test".to_owned(),
            member_roles: Vec::new(),
            member_permissions: "0".to_owned(),
            locale: "en".to_owned(),
            options: serde_json::json!({}),
            config: serde_json::json!({}),
        };
        let actions = engine
            .execute_routed_command(&original, context.clone())
            .await
            .unwrap();
        assert!(
            matches!(actions.as_slice(), [LuaAction::Reply { content, .. }] if content == "ready")
        );

        fs::write(&file, good.replace("ready", "reloaded")).unwrap();
        engine.reload().await.unwrap();
        let next = engine.command_route("budget", None, false).await.unwrap();
        assert!(matches!(
            engine
                .execute_routed_command(&original, context.clone())
                .await,
            Err(LuaEngineError::CommandChanged)
        ));
        let actions = engine.execute_routed_command(&next, context).await.unwrap();
        assert!(
            matches!(actions.as_slice(), [LuaAction::Reply { content, .. }] if content == "reloaded")
        );
    }

    #[test]
    fn test_rustybot_t_in_lua() {
        let limits = LuaLimits {
            memory_bytes: 2 * 1024 * 1024,
            instruction_limit: 100_000,
            hook_granularity: 100,
        };
        let lua = sandboxed_lua(limits).expect("sandbox init");

        let res_en: String = lua
            .load(r#"return rustybot.t("system.command_executed")"#)
            .eval()
            .expect("eval");
        assert_eq!(res_en, "Command executed successfully.");

        let res_pl: String = lua
            .load(
                r#"
                local ctx = { locale = "pl" }
                return rustybot.t("system.command_executed", ctx)
            "#,
            )
            .eval()
            .expect("eval");
        assert_eq!(res_pl, "Polecenie zostało wykonane.");

        let res_de: String = lua
            .load(
                r#"
                return t("system.rate_limited", { command = "help", seconds = "10" }, "de")
            "#,
            )
            .eval()
            .expect("eval");
        assert_eq!(
            res_de,
            "Ratenbegrenzung für Befehl `/help` überschritten. Bitte in 10 s erneut versuchen."
        );
    }

    #[test]
    fn test_rustybot_t_bounded_arguments_and_limits_issue_369() {
        let limits = LuaLimits {
            memory_bytes: 2 * 1024 * 1024,
            instruction_limit: 100_000,
            hook_granularity: 100,
        };
        let lua = sandboxed_lua(limits).expect("sandbox init");

        // 1. Key exceeds MAX_I18N_KEY_BYTES (256)
        let long_key = "k".repeat(257);
        let err_key = lua
            .load(format!(r#"return rustybot.t("{long_key}")"#))
            .eval::<String>();
        assert!(err_key.is_err(), "Key > 256 bytes must fail");
        assert!(
            err_key
                .unwrap_err()
                .to_string()
                .contains("translation key too long")
        );

        // 2. Locale exceeds MAX_I18N_LOCALE_BYTES (32)
        let long_locale = "l".repeat(33);
        let err_loc = lua
            .load(format!(
                r#"return rustybot.t("system.command_executed", "{long_locale}")"#
            ))
            .eval::<String>();
        assert!(err_loc.is_err(), "Locale > 32 bytes must fail");
        assert!(
            err_loc
                .unwrap_err()
                .to_string()
                .contains("translation locale too long")
        );

        // 3. More than MAX_I18N_ARGS (32) arguments
        let err_args_count = lua
            .load(
                r#"
                local args = {}
                for i = 1, 33 do
                    args["arg" .. i] = "val" .. i
                end
                return rustybot.t("system.command_executed", args)
            "#,
            )
            .eval::<String>();
        assert!(err_args_count.is_err(), "Arguments count > 32 must fail");
        assert!(
            err_args_count
                .unwrap_err()
                .to_string()
                .contains("too many translation arguments")
        );

        // 4. Argument key exceeds MAX_I18N_KEY_BYTES (256)
        let long_arg_key = "a".repeat(257);
        let err_arg_key = lua
            .load(format!(
                r#"
                local args = {{ ["{long_arg_key}"] = "v" }}
                return rustybot.t("system.command_executed", args)
            "#
            ))
            .eval::<String>();
        assert!(err_arg_key.is_err(), "Arg key > 256 bytes must fail");
        assert!(
            err_arg_key
                .unwrap_err()
                .to_string()
                .contains("translation argument key too long")
        );

        // 5. Argument value exceeds MAX_I18N_VALUE_BYTES (2048)
        let long_arg_val = "v".repeat(2049);
        let err_arg_val = lua
            .load(format!(
                r#"
                local args = {{ short_key = "{long_arg_val}" }}
                return rustybot.t("system.command_executed", args)
            "#
            ))
            .eval::<String>();
        assert!(err_arg_val.is_err(), "Arg value > 2048 bytes must fail");
        assert!(
            err_arg_val
                .unwrap_err()
                .to_string()
                .contains("translation argument value too long")
        );

        // 6. Total arguments budget exceeds MAX_I18N_TOTAL_ARG_BYTES (8192)
        let err_total = lua
            .load(
                r#"
                local args = {}
                -- 5 args * 1800 bytes = 9000 bytes > 8192 bytes
                for i = 1, 5 do
                    args["key" .. i] = string.rep("x", 1800)
                end
                return rustybot.t("system.command_executed", args)
            "#,
            )
            .eval::<String>();
        assert!(err_total.is_err(), "Total budget > 8192 must fail");
        assert!(
            err_total
                .unwrap_err()
                .to_string()
                .contains("total translation arguments budget exceeded")
        );

        // 7. Output exceeds MAX_I18N_OUTPUT_BYTES (4096)
        let err_output = lua
            .load(
                r#"
                -- Template: "Rate limit exceeded for command `{command}`. Try again in {seconds} s."
                -- 2040 + 2040 + template overhead > 4096 bytes
                local args = { command = string.rep("x", 2040), seconds = string.rep("y", 2040) }
                return t("system.rate_limited", args)
            "#,
            )
            .eval::<String>();
        assert!(err_output.is_err(), "Output > 4096 bytes must fail");
        assert!(
            err_output
                .unwrap_err()
                .to_string()
                .contains("translated text too long")
        );

        let ok_out = lua
            .load(
                r#"
                return t("system.rate_limited", { command = string.rep("a", 1000), seconds = string.rep("b", 1000) })
            "#,
            )
            .eval::<String>();
        assert!(
            ok_out.is_ok(),
            "Output ~2000 bytes within limit should succeed"
        );

        // 8. zuckerbot alias works identically
        let res_zucker: String = lua
            .load(r#"return zuckerbot.t("system.command_executed")"#)
            .eval()
            .expect("zuckerbot alias eval");
        assert_eq!(res_zucker, "Command executed successfully.");
    }

    #[tokio::test]
    async fn test_lua_engine_reload_with_corrupted_manifest_does_not_hang_and_preserves_registry() {
        let temp = std::env::temp_dir().join(format!(
            "test_engine_reload_{}",
            uuid::Uuid::new_v4().simple()
        ));
        std::fs::create_dir_all(&temp).unwrap();

        let valid_xml = r#"<installer version="1.0.0">
            <modules>
                <module id="test_mod" enabled="true">
                    <folder>.</folder>
                    <entry>test_mod.lua</entry>
                </module>
            </modules>
        </installer>"#;
        std::fs::write(temp.join("install.xml"), valid_xml).unwrap();
        std::fs::write(
            temp.join("test_mod.lua"),
            r#"return {
                manifest = {
                    id = "test_mod",
                    name = "Test Module",
                    version = "1.0.0",
                    description = "Test Module Description",
                    category = "general",
                    commands = {}
                }
            }"#,
        )
        .unwrap();

        let limits = LuaLimits {
            memory_bytes: 4 * 1024 * 1024,
            instruction_limit: 100_000,
            hook_granularity: 100,
        };

        let engine = LuaEngine::load(&temp, limits).expect("initial load should succeed");
        assert_eq!(engine.manifests().await.len(), 1);

        // Corrupt manifest with malformed attribute slash
        std::fs::write(temp.join("install.xml"), "<installer /broken>").unwrap();

        let reload_res = engine.reload().await;
        assert!(
            reload_res.is_err(),
            "reload on malformed manifest must return Err"
        );

        // Existing loaded registry must remain intact and unharmed
        assert_eq!(engine.manifests().await.len(), 1);

        // Corrupt manifest with unterminated UTF-8 CDATA (#141 regression)
        std::fs::write(temp.join("install.xml"), "<installer><![CDATA[éa").unwrap();

        let reload_res2 = engine.reload().await;
        assert!(
            matches!(reload_res2, Err(LuaEngineError::InvalidInstallXml { .. })),
            "reload on unclosed CDATA must return InvalidInstallXml, got {:?}",
            reload_res2
        );

        // Registry still unharmed
        assert_eq!(engine.manifests().await.len(), 1);

        let _ = std::fs::remove_dir_all(&temp);
    }

    #[test]
    fn test_sandboxed_lua_removes_print_and_warn_issue_402() {
        let limits = LuaLimits {
            memory_bytes: 2 * 1024 * 1024,
            instruction_limit: 100_000,
            hook_granularity: 100,
        };
        let lua = sandboxed_lua(limits).expect("sandbox init");

        let checks: bool = lua
            .load(
                r#"
                return print == nil
                    and _G.print == nil
                    and _ENV.print == nil
                    and warn == nil
                    and _G.warn == nil
                    and _ENV.warn == nil
                    and loadstring == nil
                "#,
            )
            .eval()
            .expect("eval checks");
        assert!(
            checks,
            "print, warn, and loadstring must be nil in sandboxed Lua"
        );

        let print_err = lua
            .load(r#"print("should fail")"#)
            .exec()
            .expect_err("calling print in sandboxed Lua must fail");
        assert!(
            print_err
                .to_string()
                .contains("attempt to call a nil value"),
            "unexpected print error: {print_err}"
        );

        let warn_err = lua
            .load(r#"warn("should fail")"#)
            .exec()
            .expect_err("calling warn in sandboxed Lua must fail");
        assert!(
            warn_err.to_string().contains("attempt to call a nil value"),
            "unexpected warn error: {warn_err}"
        );
    }
}
