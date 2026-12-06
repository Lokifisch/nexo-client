//! Where everything lives on disk.
//!
//! One root directory holds instances, the shared asset/library cache, and
//! account storage. Shared caching across instances is the whole reason
//! instances aren't self-contained folders: Minecraft's asset objects and
//! Maven libraries are identical across every instance on the same version,
//! and re-downloading ~200 MB per instance would be absurd.

use crate::error::{Error, IoContext, Result};
use std::path::{Path, PathBuf};

#[derive(Debug, Clone)]
pub struct Paths {
    root: PathBuf,
}

impl Paths {
    /// Resolves the platform data directory:
    /// - Linux: `~/.local/share/nexo`
    /// - Windows: `%APPDATA%\Nexo\data`
    /// - macOS: `~/Library/Application Support/dev.nexoclient.nexo`
    pub fn discover() -> Result<Self> {
        let dirs =
            directories::ProjectDirs::from("dev", "nexoclient", "nexo").ok_or(Error::NoDataDir)?;
        Ok(Self {
            root: dirs.data_dir().to_path_buf(),
        })
    }

    /// Points every path at `root` instead of the platform default. Used by
    /// tests and by portable installs that keep their data next to the binary.
    pub fn with_root(root: impl Into<PathBuf>) -> Self {
        Self { root: root.into() }
    }

    pub fn root(&self) -> &Path {
        &self.root
    }

    /// One subdirectory per instance, keyed by the instance's slug.
    pub fn instances(&self) -> PathBuf {
        self.root.join("instances")
    }

    pub fn instance(&self, id: &str) -> PathBuf {
        self.instances().join(id)
    }

    /// Vanilla launcher layout, so an instance directory is recognizable to
    /// anyone who has poked at `.minecraft` before.
    pub fn instance_mods(&self, id: &str) -> PathBuf {
        self.instance(id).join("mods")
    }

    /// Shared across instances — see the module note on why.
    pub fn libraries(&self) -> PathBuf {
        self.root.join("libraries")
    }

    pub fn assets(&self) -> PathBuf {
        self.root.join("assets")
    }

    pub fn asset_objects(&self) -> PathBuf {
        self.assets().join("objects")
    }

    pub fn asset_indexes(&self) -> PathBuf {
        self.assets().join("indexes")
    }

    /// Per-version client jars and their JSON manifests.
    pub fn versions(&self) -> PathBuf {
        self.root.join("versions")
    }

    /// One subdirectory per hosted Paper server, keyed by id. Shared with
    /// Nexo Mod — see `Mod/docs/PAPER-SERVER-REGISTRY.md`.
    pub fn paper_servers(&self) -> PathBuf {
        self.root.join("paper-servers")
    }

    pub fn paper_server(&self, id: &str) -> PathBuf {
        self.paper_servers().join(id)
    }

    /// Servers created from scratch by the launcher (`hosting`), keyed by id.
    /// Separate from `paper-servers/`: that layout is a contract with the Mod
    /// and every record in it is a converted singleplayer world.
    pub fn servers(&self) -> PathBuf {
        self.root.join("servers")
    }

    /// Scratch space for sandboxed games: the home folder they see (`persist`) and the files the launcher
    /// gives them to run (`launcher`, which a game can't write to). See `sandbox`.
    pub fn sandbox(&self) -> PathBuf {
        self.root.join("sandbox")
    }

    /// Runtimes we downloaded ourselves, when no suitable system JDK exists.
    pub fn java_runtimes(&self) -> PathBuf {
        self.root.join("java")
    }

    /// The encrypted store shared with Nexo Mod. Both halves of the project
    /// read and write this one file, which is what lets an account added in
    /// the launcher appear in the in-game switcher.
    pub fn accounts_file(&self) -> PathBuf {
        self.root.join("accounts.dat")
    }

    /// The launcher's original plaintext store. Only read, and only to
    /// migrate it into [`Self::accounts_file`] once.
    pub fn legacy_accounts_file(&self) -> PathBuf {
        self.root.join("accounts.json")
    }

    pub fn settings_file(&self) -> PathBuf {
        self.root.join("settings.json")
    }

    /// One JSON line per finished game session; see `stats`. Local only.
    pub fn stats_file(&self) -> PathBuf {
        self.root.join("sessions.jsonl")
    }

    /// One small file per game that is up right now; see `stats::begin`.
    pub fn stats_open_dir(&self) -> PathBuf {
        self.root.join("sessions-open")
    }

    /// Creates the directories that must exist before anything else runs.
    pub async fn ensure(&self) -> Result<()> {
        for dir in [
            self.root.clone(),
            self.instances(),
            self.libraries(),
            self.asset_objects(),
            self.asset_indexes(),
            self.versions(),
            self.java_runtimes(),
        ] {
            tokio::fs::create_dir_all(&dir).await.ctx(&dir)?;
        }
        Ok(())
    }
}
