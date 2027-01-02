//! A small locator stays at the platform default so the UI, CLI and daemon can
//! find the same database without first opening it. Only desktop startup may
//! commit a pending change, before any services or preferences are opened.
use anyhow::{Context, Result, ensure};
use serde::{Deserialize, Serialize};
use std::{
    fs,
    io::Write,
    path::{Path, PathBuf},
};

#[cfg(feature = "desktop")]
mod migrate;

const LOCATOR: &str = "workspace-location.json";
const UNAVAILABLE: &str = "应用数据目录不可用";

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub(crate) struct Location {
    #[serde(skip)]
    base: PathBuf,
    current: PathBuf,
    pub pending: Option<PathBuf>,
}

fn prepare(path: &Path) -> Result<PathBuf> {
    ensure!(!path.as_os_str().is_empty(), UNAVAILABLE);
    let mut builder = fs::DirBuilder::new();
    #[cfg(unix)]
    {
        use std::os::unix::fs::DirBuilderExt;
        builder.mode(0o700);
    }
    builder.recursive(true).create(path)?;
    Ok(path.canonicalize()?)
}

impl Location {
    pub(crate) fn configured() -> Result<Option<Self>> {
        if std::env::var_os("STARS_DATA_DIR").is_some() {
            return Ok(None);
        }
        let dirs = directories::ProjectDirs::from("dev", "Stars", "Stars")
            .context("无法定位应用数据目录")?;
        #[cfg(not(test))]
        let base = prepare(dirs.data_local_dir())?;
        #[cfg(test)]
        let base = {
            // Never create test worktrees or change settings in the user's profile.
            thread_local! {
                static BASE: tempfile::TempDir = tempfile::tempdir().expect("test data directory");
            }
            BASE.with(|dir| prepare(&dir.path().join(dirs.project_path())))?
        };
        Self::load(&base).map(Some)
    }

    pub(crate) fn load(base: &Path) -> Result<Self> {
        let file = base.join(LOCATOR);
        let metadata = match file.symlink_metadata() {
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => {
                return Ok(Self {
                    base: base.to_owned(),
                    current: base.to_owned(),
                    pending: None,
                });
            }
            result => result?,
        };
        ensure!(
            metadata.is_file() && metadata.len() <= 64 * 1024,
            UNAVAILABLE
        );
        let mut location: Self = serde_json::from_slice(&fs::read(file)?)?;
        location.base = base.to_owned();
        // A disconnected drive must not silently create an empty replacement database.
        ensure!(
            location.current.is_absolute()
                && location.current.is_dir()
                && location.current.canonicalize()? == location.current
                && (location.current == base
                    || location.current.join("workspaces.sqlite3").is_file()),
            UNAVAILABLE
        );
        Ok(location)
    }

    #[cfg(feature = "desktop")]
    fn save(&self) -> Result<()> {
        let mut file = tempfile::NamedTempFile::new_in(&self.base)?;
        file.write_all(&serde_json::to_vec(self)?)?;
        file.as_file().sync_all()?;
        file.persist(self.base.join(LOCATOR))?;
        Ok(())
    }

    #[cfg(feature = "desktop")]
    pub(crate) fn schedule(&self, target: Option<&Path>) -> Result<Self> {
        ensure!(*self == Self::load(&self.base)?, UNAVAILABLE);
        let mut next = self.clone();
        next.pending = target.map(|dir| self.validate(dir)).transpose()?;
        next.save()?;
        Ok(next)
    }

    #[cfg(feature = "desktop")]
    fn validate(&self, path: &Path) -> Result<PathBuf> {
        const EMPTY: &str = "请选择一个可写的空目录";
        let folder = path.canonicalize().context(EMPTY)?;
        ensure!(folder.is_dir() && folder.to_str().is_some(), EMPTY);
        ensure!(
            !folder.starts_with(&self.current)
                && !self.current.starts_with(&folder)
                && !folder.starts_with(&self.base)
                && !self.base.starts_with(&folder),
            "请选择不同的目录，且两个目录不能互相包含"
        );
        for parent in folder.ancestors() {
            ensure!(
                !parent.join(".git").try_exists()?,
                "应用数据目录不能位于 Git 仓库内"
            );
        }
        #[cfg(unix)]
        {
            use std::os::unix::fs::MetadataExt;
            let metadata = folder.metadata()?;
            // SAFETY: geteuid has no arguments or caller-side preconditions.
            let user = unsafe { libc::geteuid() };
            ensure!(
                metadata.uid() == user && metadata.mode() & 0o022 == 0,
                "请选择仅自己可写的目录"
            );
        }
        for entry in fs::read_dir(&folder).context(EMPTY)? {
            let entry = entry?;
            // Finder may leave metadata. A previous failed attempt can leave an empty lock.
            let name = entry.file_name();
            ensure!(
                entry.file_type()?.is_file()
                    && (name == ".DS_Store"
                        || (name == "control.lock" && entry.metadata()?.len() == 0)),
                EMPTY
            );
        }
        tempfile::NamedTempFile::new_in(&folder).context(EMPTY)?;
        Ok(folder)
    }
}

fn resolve() -> Result<PathBuf> {
    if let Some(dir) = std::env::var_os("STARS_DATA_DIR") {
        return prepare(Path::new(&dir));
    }
    Ok(Location::configured()?.context(UNAVAILABLE)?.current)
}

pub(super) fn directory() -> Result<PathBuf> {
    // All services in the process use one root, including late database opens.
    #[cfg(not(test))]
    {
        static ROOT: std::sync::LazyLock<Result<PathBuf, String>> =
            std::sync::LazyLock::new(|| resolve().map_err(|err| format!("{err:#}")));
        ROOT.clone().map_err(anyhow::Error::msg)
    }
    #[cfg(test)]
    resolve()
}

#[cfg(all(test, feature = "desktop"))]
mod tests;
