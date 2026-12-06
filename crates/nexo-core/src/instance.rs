//! Instance model and on-disk store.
//!
//! Each instance is a self-describing directory: its metadata lives in a
//! `nexo-instance.json` inside it rather than in one central registry file.
//! That means an instance can be copied, backed up, or hand-edited without
//! the app losing track of it, and a corrupt instance can't take the whole
//! list down with it.

use crate::error::{Error, IoContext, Result};
use crate::util::{is_safe_id, is_safe_version, slugify};
use serde::{Deserialize, Serialize};
use std::path::PathBuf;
use std::time::{SystemTime, UNIX_EPOCH};

/// Filename of the per-instance metadata document.
pub(crate) const MANIFEST: &str = "nexo-instance.json";

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Default)]
#[serde(rename_all = "lowercase")]
pub enum Loader {
    Vanilla,
    #[default]
    Fabric,
}

impl Loader {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Vanilla => "vanilla",
            Self::Fabric => "fabric",
        }
    }

    /// What Modrinth calls this loader in search facets. Vanilla instances
    /// can't take mods at all, hence the `Option`.
    pub fn modrinth_facet(self) -> Option<&'static str> {
        match self {
            Self::Vanilla => None,
            Self::Fabric => Some("fabric"),
        }
    }
}

impl std::fmt::Display for Loader {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(match self {
            Self::Vanilla => "Vanilla",
            Self::Fabric => "Fabric",
        })
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Instance {
    /// Slug, and also the directory name — see [`crate::paths::Paths::instance`].
    pub id: String,
    pub name: String,
    pub game_version: String,
    pub loader: Loader,
    /// Resolved Fabric loader build. `None` until the instance is installed.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub loader_version: Option<String>,

    pub created_at: u64,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub last_played: Option<u64>,

    /// Heap ceiling in MiB. `None` follows the global setting.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub memory_mb: Option<u32>,
    /// Overrides Java autodetection for this instance only.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub java_path: Option<PathBuf>,
    /// Sandbox on or off for this instance. `None` follows the global setting.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub sandbox: Option<bool>,
    /// What this instance's sandbox allows. `None` follows the global default permissions.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub sandbox_policy: Option<crate::sandbox::SandboxPolicy>,

    /// Content installed into `mods/`, tracked so the UI can list, update,
    /// and remove mods without re-reading jar metadata off disk.
    #[serde(default)]
    pub mods: Vec<InstalledMod>,
}

impl Instance {
    /// Rejects values that end up in paths or URLs: an instance's manifest is
    /// a hand-editable file, so none of this can be assumed well-formed.
    /// `dir_name` is the directory the manifest was read from, when known.
    pub fn validate(&self, dir_name: Option<&str>) -> Result<()> {
        if !is_safe_id(&self.id) || dir_name.is_some_and(|d| d != self.id) {
            return Err(Error::invalid(format!("invalid instance id '{}'", self.id)));
        }
        if !is_safe_version(&self.game_version)
            || self
                .loader_version
                .as_deref()
                .is_some_and(|v| !is_safe_version(v))
        {
            return Err(Error::invalid(format!(
                "instance '{}' has an invalid game or loader version",
                self.id
            )));
        }
        Ok(())
    }

    pub fn new(name: impl Into<String>, game_version: impl Into<String>, loader: Loader) -> Self {
        let name = name.into();
        Self {
            id: slugify(&name),
            name,
            game_version: game_version.into(),
            loader,
            loader_version: None,
            created_at: now(),
            last_played: None,
            memory_mb: None,
            java_path: None,
            sandbox: None,
            sandbox_policy: None,
            mods: Vec::new(),
        }
    }

    /// True once the instance has everything it needs to launch.
    pub fn is_installed(&self) -> bool {
        self.loader == Loader::Vanilla || self.loader_version.is_some()
    }

    pub fn find_mod(&self, project_id: &str) -> Option<&InstalledMod> {
        self.mods.iter().find(|m| m.project_id == project_id)
    }

    pub fn has_mod(&self, project_id: &str) -> bool {
        self.find_mod(project_id).is_some()
    }
}

fn enabled_by_default() -> bool {
    true
}

/// One jar in the instance's `mods/` folder, plus where it came from.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct InstalledMod {
    /// Modrinth project id, or a `nexo:`-prefixed synthetic id for
    /// first-party content that isn't published there.
    pub project_id: String,
    pub name: String,
    pub version_id: String,
    pub version_number: String,
    /// Filename within `mods/`.
    pub file_name: String,
    pub source: ModSource,
    /// Disabled mods keep their jar but get a `.disabled` suffix, the
    /// convention every Fabric-aware launcher uses.
    #[serde(default = "enabled_by_default")]
    pub enabled: bool,
    /// Which Nexo Mod edition this jar is, for [`ModSource::NexoMod`] entries.
    /// `None` on everything else, and on entries written before the editions
    /// existed — [`crate::nexo_mod::installed_edition`] falls back to the file
    /// name for those.
    #[serde(
        default,
        deserialize_with = "crate::nexo_mod::deserialize_edition",
        skip_serializing_if = "Option::is_none"
    )]
    pub edition: Option<crate::nexo_mod::Edition>,
    /// SHA-256 of the jar as the launcher wrote it, on [`ModSource::NexoMod`]
    /// entries from 0.11 on. A file that no longer matches was put there by hand,
    /// so automatic updates leave it alone.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub sha256: Option<String>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ModSource {
    Modrinth,
    /// Nexo Mod itself, installed from its GitHub releases.
    NexoMod,
    /// Dropped in by the user from a local file.
    Local,
}

/// Brings the mod list in line with the folder, which the game can change too (the in-game
/// mod store installs, switches and removes jars). In memory; the next save keeps it.
fn reconcile(instance: &mut Instance, dir: &std::path::Path) {
    let mods = dir.join("mods");
    let Ok(entries) = std::fs::read_dir(&mods) else {
        return;
    };
    let mut on_disk: std::collections::BTreeMap<String, bool> = Default::default();
    for entry in entries.flatten() {
        let Ok(name) = entry.file_name().into_string() else { continue };
        // Follows links: a linked jar loads like any other.
        if !entry.path().is_file() {
            continue;
        }
        if name.ends_with(".jar") {
            on_disk.insert(name, true);
        } else if let Some(base) = name.strip_suffix(".disabled").filter(|b| b.ends_with(".jar")) {
            on_disk.entry(base.to_string()).or_insert(false);
        }
    }
    let elsewhere = |name: &str| {
        ["resourcepacks", "shaderpacks"].iter().any(|folder| {
            dir.join(folder).join(name).exists() || dir.join(folder).join(format!("{name}.disabled")).exists()
        })
    };
    // Nexo Mod's own entry is left for its updater to judge.
    instance.mods.retain_mut(|m| match on_disk.get(&m.file_name) {
        Some(enabled) => {
            m.enabled = *enabled;
            true
        }
        None => m.source == ModSource::NexoMod || !m.file_name.ends_with(".jar") || elsewhere(&m.file_name),
    });
    for (file_name, enabled) in on_disk {
        if instance.mods.iter().any(|m| m.file_name == file_name) {
            continue;
        }
        instance.mods.push(InstalledMod {
            project_id: format!("local:{file_name}"),
            name: file_name.trim_end_matches(".jar").to_string(),
            version_id: String::new(),
            version_number: "local file".to_string(),
            file_name,
            source: ModSource::Local,
            enabled,
            edition: None,
            sha256: None,
        });
    }
}

#[derive(Debug, Clone)]
pub struct InstanceStore {
    paths: crate::paths::Paths,
}

impl InstanceStore {
    pub fn new(paths: crate::paths::Paths) -> Self {
        Self { paths }
    }

    /// Reads every instance directory. A directory whose manifest is missing
    /// or unparseable is skipped with a warning rather than failing the whole
    /// load — one hand-edited file shouldn't hide the user's other instances.
    pub async fn list(&self) -> Result<Vec<Instance>> {
        let dir = self.paths.instances();
        if !dir.exists() {
            return Ok(Vec::new());
        }

        let mut entries = tokio::fs::read_dir(&dir).await.ctx(&dir)?;
        let mut instances = Vec::new();

        while let Some(entry) = entries.next_entry().await.ctx(&dir)? {
            if !entry.file_type().await.ctx(entry.path())?.is_dir() {
                continue;
            }
            let manifest = entry.path().join(MANIFEST);
            if !manifest.exists() {
                continue;
            }
            match self.read_manifest(&manifest).await {
                Ok(instance) => instances.push(instance),
                Err(err) => {
                    tracing::warn!(path = %manifest.display(), %err, "skipping unreadable instance");
                }
            }
        }

        instances.sort_by(|a, b| {
            b.last_played
                .cmp(&a.last_played)
                .then_with(|| a.name.cmp(&b.name))
        });
        Ok(instances)
    }

    async fn read_manifest(&self, path: &std::path::Path) -> Result<Instance> {
        let raw = tokio::fs::read(path).await.ctx(path)?;
        let instance: Instance = serde_json::from_slice(&raw)?;
        let dir_name = path
            .parent()
            .and_then(|p| p.file_name())
            .and_then(|n| n.to_str());
        instance.validate(dir_name)?;
        let mut instance = instance;
        if let Some(dir) = path.parent() {
            reconcile(&mut instance, dir);
        }
        Ok(instance)
    }

    pub async fn get(&self, id: &str) -> Result<Instance> {
        if !is_safe_id(id) {
            return Err(Error::invalid(format!("no instance named '{id}'")));
        }
        let manifest = self.paths.instance(id).join(MANIFEST);
        if !manifest.exists() {
            return Err(Error::invalid(format!("no instance named '{id}'")));
        }
        self.read_manifest(&manifest).await
    }

    /// Writes the manifest, creating the instance directory tree if needed.
    pub async fn save(&self, instance: &Instance) -> Result<()> {
        instance.validate(None)?;
        let dir = self.paths.instance(&instance.id);
        let mods = self.paths.instance_mods(&instance.id);
        tokio::fs::create_dir_all(&mods).await.ctx(&mods)?;

        let manifest = dir.join(MANIFEST);
        let json = serde_json::to_vec_pretty(instance)?;
        // Write-then-rename so a crash mid-write can't leave a truncated
        // manifest that would make the instance vanish from the list.
        let temp = dir.join(format!("{MANIFEST}.tmp"));
        tokio::fs::write(&temp, &json).await.ctx(&temp)?;
        tokio::fs::rename(&temp, &manifest).await.ctx(&manifest)?;
        Ok(())
    }

    /// Reserves a unique id for `name`, suffixing `-2`, `-3`, … if the
    /// obvious slug is taken.
    pub async fn create(&self, name: &str, game_version: &str, loader: Loader) -> Result<Instance> {
        if !is_safe_version(game_version) {
            return Err(Error::invalid(format!(
                "invalid Minecraft version '{game_version}'"
            )));
        }
        let mut instance = Instance::new(name, game_version, loader);
        let base = instance.id.clone();
        let mut n = 2;
        while self.paths.instance(&instance.id).exists() {
            instance.id = format!("{base}-{n}");
            n += 1;
        }
        self.save(&instance).await?;
        Ok(instance)
    }

    /// Deletes the instance directory and everything in it, including saves.
    pub async fn delete(&self, id: &str) -> Result<()> {
        if !is_safe_id(id) {
            return Err(Error::invalid(format!("invalid instance id '{id}'")));
        }
        let dir = self.paths.instance(id);
        if dir.exists() {
            tokio::fs::remove_dir_all(&dir).await.ctx(&dir)?;
        }
        Ok(())
    }
}

pub fn now() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_secs())
        .unwrap_or_default()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[tokio::test]
    async fn create_dedupes_ids_for_same_name() {
        let temp = std::env::temp_dir().join(format!("nexo-test-{}", uuid::Uuid::new_v4()));
        let paths = crate::paths::Paths::with_root(&temp);
        paths.ensure().await.unwrap();
        let store = InstanceStore::new(paths);

        let a = store
            .create("My Pack", "26.1.2", Loader::Fabric)
            .await
            .unwrap();
        let b = store
            .create("My Pack", "26.1.2", Loader::Fabric)
            .await
            .unwrap();

        assert_eq!(a.id, "my-pack");
        assert_eq!(b.id, "my-pack-2");
        assert_eq!(store.list().await.unwrap().len(), 2);

        tokio::fs::remove_dir_all(&temp).await.ok();
    }

    #[tokio::test]
    async fn hostile_ids_and_versions_are_refused() {
        let temp = std::env::temp_dir().join(format!("nexo-test-{}", uuid::Uuid::new_v4()));
        let paths = crate::paths::Paths::with_root(&temp);
        paths.ensure().await.unwrap();
        let store = InstanceStore::new(paths);

        assert!(
            store
                .create("x", "../../etc", Loader::Fabric)
                .await
                .is_err()
        );
        assert!(store.get("../..").await.is_err());
        assert!(store.delete("..").await.is_err());

        // A manifest whose id disagrees with its directory is skipped.
        let ok = store
            .create("Real", "26.1.2", Loader::Fabric)
            .await
            .unwrap();
        let mut forged = ok.clone();
        forged.id = "other".into();
        let json = serde_json::to_vec(&forged).unwrap();
        tokio::fs::write(temp.join("instances/real").join(MANIFEST), json)
            .await
            .unwrap();
        assert!(store.get("real").await.is_err());
        assert!(store.list().await.unwrap().is_empty());

        let mut bad = ok.clone();
        bad.loader_version = Some("1/../2".into());
        assert!(store.save(&bad).await.is_err());

        tokio::fs::remove_dir_all(&temp).await.ok();
    }

    #[tokio::test]
    async fn roundtrips_through_disk() {
        let temp = std::env::temp_dir().join(format!("nexo-test-{}", uuid::Uuid::new_v4()));
        let paths = crate::paths::Paths::with_root(&temp);
        paths.ensure().await.unwrap();
        let store = InstanceStore::new(paths);

        let mut instance = store
            .create("Roundtrip", "26.1.2", Loader::Fabric)
            .await
            .unwrap();
        instance.loader_version = Some("0.19.3".into());
        instance.memory_mb = Some(4096);
        store.save(&instance).await.unwrap();

        let loaded = store.get(&instance.id).await.unwrap();
        assert_eq!(loaded.loader_version.as_deref(), Some("0.19.3"));
        assert_eq!(loaded.memory_mb, Some(4096));
        assert!(loaded.is_installed());

        tokio::fs::remove_dir_all(&temp).await.ok();
    }
}

#[cfg(test)]
mod reconcile_tests {
    use super::*;

    #[test]
    fn the_list_follows_the_mods_folder() {
        let dir = std::env::temp_dir().join(format!("nexo-reconcile-{}", std::process::id()));
        std::fs::create_dir_all(dir.join("mods")).unwrap();
        std::fs::write(dir.join("mods/new.jar"), b"").unwrap();
        let mut instance = Instance::new("t", "26.3", Loader::Fabric);
        reconcile(&mut instance, &dir);
        assert_eq!(instance.mods.len(), 1);
        assert!(instance.mods[0].enabled);
        std::fs::rename(dir.join("mods/new.jar"), dir.join("mods/new.jar.disabled")).unwrap();
        reconcile(&mut instance, &dir);
        assert!(!instance.mods[0].enabled);
        std::fs::remove_file(dir.join("mods/new.jar.disabled")).unwrap();
        reconcile(&mut instance, &dir);
        assert!(instance.mods.is_empty());
        std::fs::remove_dir_all(dir).unwrap();
    }
}
