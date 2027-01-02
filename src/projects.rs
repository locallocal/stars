//! Blocking project operations. Only send the resulting snapshots to the UI.
mod edit;
pub(crate) use edit::{editable_text, save_text};

use crate::redaction::redact;
use anyhow::{Context, Result, bail, ensure};
use sha2::{Digest, Sha256};
use std::{
    collections::BTreeMap,
    fs::{self, OpenOptions},
    io::{ErrorKind, Read},
    path::{Component, Path, PathBuf},
    process::{Command, Stdio},
};

const MAX_FILES: usize = 20_000;
pub(crate) const MAX_BYTES: usize = 512 * 1024;
// A replacement patch contains both versions, plus prefixes and headers.
const MAX_DIFF_BYTES: usize = 2 * 1024 * 1024;
const MAX_SCAN_BYTES: usize = 8 * 1024 * 1024;

#[derive(Clone, Copy, PartialEq, Eq)]
enum Access {
    Text,
    Edit,
    Diff,
}

impl Access {
    fn limit(self) -> u64 {
        match self {
            Self::Diff => MAX_DIFF_BYTES as u64,
            Self::Text | Self::Edit => MAX_BYTES as u64,
        }
    }

    fn check_size(self, bytes: u64) -> Result<()> {
        if bytes > self.limit() {
            match self {
                Self::Diff => bail!("Diff 超过 2 MiB，已停止预览"),
                Self::Text | Self::Edit => bail!("文件超过 512 KiB，已停止预览"),
            }
        }
        Ok(())
    }
}

#[derive(Debug, Default, Clone, PartialEq, Eq)]
pub struct Snapshot {
    pub root: PathBuf,
    pub branch: String,
    pub is_git: bool,
    pub worktrees: Vec<Worktree>,
    pub files: Vec<String>,
    pub changes: Vec<Change>,
    pub added: usize,
    pub deleted: usize,
    pub truncated: bool,
}

#[derive(Debug, Default, Clone, PartialEq, Eq)]
pub struct Worktree {
    pub path: PathBuf,
    pub branch: String,
}

#[derive(Debug, Default, Clone, PartialEq, Eq)]
pub struct Change {
    pub path: String,
    pub status: String,
    pub added: usize,
    pub deleted: usize,
    pub binary: bool,
}

// Never let a CLI's inherited Git environment redirect operations to a different
// repository. In particular, arguments after "--" are literal *file names*.
pub(crate) fn git(root: &Path) -> Command {
    let mut cmd = Command::new("git");
    crate::integrations::scrub(&mut cmd);
    for key in [
        "GIT_DIR",
        "GIT_WORK_TREE",
        "GIT_COMMON_DIR",
        "GIT_INDEX_FILE",
        "GIT_OBJECT_DIRECTORY",
        "GIT_ALTERNATE_OBJECT_DIRECTORIES",
        "GIT_GLOB_PATHSPECS",
        "GIT_NOGLOB_PATHSPECS",
        "GIT_ICASE_PATHSPECS",
        "GIT_CONFIG_COUNT",
        "GIT_CONFIG_PARAMETERS",
    ] {
        cmd.env_remove(key);
    }
    cmd.current_dir(root)
        .stdin(Stdio::null())
        .env("GIT_TERMINAL_PROMPT", "0")
        .env("GIT_OPTIONAL_LOCKS", "0")
        .args([
            "--literal-pathspecs",
            "--no-pager",
            "-c",
            "core.quotepath=false",
            "-c",
            "core.fsmonitor=false",
            "-c",
            "core.hooksPath=/dev/null",
            "-c",
            "core.bigFileThreshold=1m",
        ]);
    cmd
}

pub(crate) fn run(cmd: &mut Command) -> Result<String> {
    let output = cmd.output().context("无法启动 git，请检查 Git 安装")?;
    ensure!(
        output.status.success(),
        "Git 操作失败 · {}",
        redact(String::from_utf8_lossy(&output.stderr).trim())
    );
    String::from_utf8(output.stdout).context("Git 输出包含非 UTF-8 文件名或内容")
}

fn git_root(dir: &Path) -> Result<Option<PathBuf>> {
    let path = fs::canonicalize(dir).context("项目路径不可用")?;
    ensure!(path.is_dir(), "请选择项目目录");
    match run(git(&path).args(["rev-parse", "--show-toplevel"])) {
        Ok(top) => Ok(Some(fs::canonicalize(top.trim_end_matches(['\n', '\r']))?)),
        Err(error) if path.join(".git").exists() => Err(error),
        Err(_) => Ok(None),
    }
}

fn worktrees(root: &Path) -> Result<Vec<Worktree>> {
    let data = run(git(root).args(["worktree", "list", "--porcelain", "-z"]))?;
    let mut trees = Vec::new();
    for block in data.split("\0\0") {
        let mut tree = Worktree::default();
        for line in block.split('\0') {
            if let Some(path) = line.strip_prefix("worktree ") {
                tree.path = PathBuf::from(path);
            } else if let Some(branch) = line.strip_prefix("branch refs/heads/") {
                tree.branch = branch.into();
            } else if let Some(oid) = line.strip_prefix("HEAD ") {
                tree.branch = format!("detached@{}", &oid[..oid.len().min(8)]);
            }
        }
        // Bare and prunable entries are not launchable working directories.
        if !tree.branch.is_empty() && tree.path.is_dir() {
            trees.push(tree);
        }
    }
    Ok(trees)
}

pub fn create_worktree(root: &Path, slug: &str) -> Result<Worktree> {
    create_worktree_at(root, slug, "HEAD")
}

fn valid_worktree_name(slug: &str) -> bool {
    (1..=64).contains(&slug.len())
        && slug
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || b == b'-' || b == b'_')
}

/// Scoped to the canonical source checkout, even for repositories with the same name.
fn worktree_directory(root: &Path) -> Result<PathBuf> {
    let name = root.file_name().context("不支持在根目录创建工作树")?;
    let label: String = name.to_string_lossy().chars().take(48).collect();
    let digest = format!("{:x}", Sha256::digest(root.as_os_str().as_encoded_bytes()));
    Ok(Path::new("worktrees").join(format!("{label}-{}", &digest[..16])))
}

fn prepare_worktree_directory(data: &Path, root: &Path) -> Result<PathBuf> {
    const UNAVAILABLE: &str = "工作树目录不可用，请检查应用数据目录中的 worktrees 文件夹。";
    let mut directory = data.to_owned();
    let mut builder = fs::DirBuilder::new();
    #[cfg(unix)]
    {
        use std::os::unix::fs::DirBuilderExt;
        builder.mode(0o700);
    }
    // Validate each level before creating its child. A pre-existing symlink
    // must not redirect a checkout outside the selected data directory.
    for component in worktree_directory(root)?.iter() {
        directory.push(component);
        match builder.create(&directory) {
            Ok(()) => continue,
            Err(e) if e.kind() == ErrorKind::AlreadyExists => {}
            Err(e) => return Err(e).context(UNAVAILABLE),
        }
        ensure!(
            directory.symlink_metadata().context(UNAVAILABLE)?.is_dir()
                && directory.canonicalize().context(UNAVAILABLE)? == directory,
            UNAVAILABLE
        );
    }
    Ok(directory)
}

/// The data root can change. Previously registered worktrees stay in place,
/// including those created next to the source checkout by older versions.
pub(crate) fn matches_worktree_path(root: &Path, slug: &str, path: &Path) -> Result<bool> {
    if !valid_worktree_name(slug) {
        return Ok(false);
    }
    let mut previous = root
        .file_name()
        .context("不支持在根目录创建工作树")?
        .to_owned();
    previous.push(format!("-wt-{slug}"));
    Ok(path == root.with_file_name(previous)
        || path.ends_with(worktree_directory(root)?.join(slug)))
}

/// A race pins one immutable commit before creating any of its candidates.
pub(crate) fn create_worktree_at(root: &Path, slug: &str, start: &str) -> Result<Worktree> {
    ensure!(
        start == "HEAD"
            || (matches!(start.len(), 40 | 64) && start.bytes().all(|b| b.is_ascii_hexdigit())),
        "无效的起点提交"
    );
    let slug = slug.strip_prefix("wt/").unwrap_or(slug);
    ensure!(
        valid_worktree_name(slug),
        "工作树名称须为 1–64 位英文字母、数字、短横线或下划线"
    );
    let root = git_root(root)?.context("普通目录无法创建工作树，请选择 Git 项目")?;
    ensure!(has_head(&root), "请先在仓库中创建首个提交");
    let data = crate::store::Store::directory()?;
    let path = prepare_worktree_directory(&data, &root)?.join(slug);
    ensure!(
        matches!(fs::symlink_metadata(&path), Err(e) if e.kind() == ErrorKind::NotFound),
        "目标目录已存在或无法访问，请换一个工作树名称"
    );
    let branch = format!("wt/{slug}");
    // No force, checkout, or reset of the original worktree. Git creates a
    // fresh branch from the selected commit.
    run(git(&root)
        .args(["worktree", "add", "-q", "-b", &branch, "--"])
        .arg(&path)
        .arg(start))?;
    if data.join("workspaces.sqlite3").is_file() {
        crate::store::Store::open()?.register_tree(&root, &path)?;
    }
    crate::recipe::initialize(&root, &path)?;
    Ok(Worktree { path, branch })
}

fn has_head(root: &Path) -> bool {
    run(git(root).args(["rev-parse", "--verify", "--quiet", "HEAD"])).is_ok()
}

fn diff_command(root: &Path, flags: &[&str]) -> Result<Command> {
    // An unborn branch has staged changes but no HEAD. Ask Git to compute
    // the empty-tree ID for this repository's object format, without writing.
    let base = if has_head(root) {
        "HEAD".to_owned()
    } else {
        run(git(root).args(["hash-object", "-t", "tree", "--stdin"]))?
    };
    let mut cmd = git(root);
    // Git otherwise reports long text as binary before producing any rows.
    cmd.arg("-c")
        .arg(format!("core.bigFileThreshold={MAX_DIFF_BYTES}"));
    cmd.args([
        "diff",
        "--no-ext-diff",
        "--no-textconv",
        "--no-renames",
        "--no-color",
    ])
    .args(flags)
    .arg(base.trim())
    .arg("--");
    Ok(cmd)
}

// A single diff against HEAD combines staged and unstaged changes without
// double counting. With --no-renames each record always names exactly one path.
fn tracked_changes(root: &Path) -> Result<BTreeMap<String, Change>> {
    let data = run(&mut diff_command(root, &["--raw", "--numstat", "-z"])?)?;
    let mut records = data.split_terminator('\0');
    let mut changes = BTreeMap::new();
    while let Some(record) = records.next() {
        if record.starts_with(':') {
            let status = record.split_whitespace().last().context("Git 状态缺失")?;
            let path = records.next().context("Git 路径缺失")?;
            changes.insert(
                path.to_owned(),
                Change {
                    path: path.into(),
                    status: status.into(),
                    ..Default::default()
                },
            );
        } else {
            let mut fields = record.splitn(3, '\t');
            let a = fields.next().context("Git 增加行数缺失")?;
            let d = fields.next().context("Git 删除行数缺失")?;
            let path = fields.next().context("Git 路径缺失")?;
            if let Some(item) = changes.get_mut(path) {
                item.added = a.parse().unwrap_or(0);
                item.deleted = d.parse().unwrap_or(0);
                item.binary = a == "-" || d == "-";
            }
        }
    }
    Ok(changes)
}

pub fn inspect(root: &Path) -> Result<Snapshot> {
    let Some(root) = git_root(root)? else {
        let mut snapshot = Snapshot {
            root: fs::canonicalize(root)?,
            branch: "Local".into(),
            ..Default::default()
        };
        scan_directory(&mut snapshot)?;
        return Ok(snapshot);
    };
    let worktrees = worktrees(&root)?;
    let branch = worktrees
        .iter()
        .find(|tree| tree.path == root)
        .map(|tree| tree.branch.clone())
        .unwrap_or_else(|| "HEAD".into());
    let mut changes = tracked_changes(&root)?;
    let mut snapshot = Snapshot {
        root,
        branch,
        worktrees,
        is_git: true,
        ..Default::default()
    };

    let files = run(git(&snapshot.root).args([
        "ls-files",
        "-z",
        "-t",
        "--cached",
        "--others",
        "--exclude-standard",
    ]))?;
    let mut budget = MAX_SCAN_BYTES;
    for entry in files.split_terminator('\0') {
        let Some((tag, path)) = entry.split_once(' ') else {
            continue;
        };
        if path.ends_with('/') || tag == "S" {
            continue;
        }
        if snapshot.files.len() == MAX_FILES {
            snapshot.truncated = true;
            break;
        }
        if tag == "?" {
            let mut item = Change {
                path: path.to_owned(),
                status: "?".into(),
                ..Default::default()
            };
            // Git's numstat excludes untracked files. Bound the work spent
            // inspecting them, especially on freshly initialized repositories.
            if let Ok(Some((file, meta))) = checked(&snapshot.root, path, Access::Diff) {
                if meta.len() > budget as u64 {
                    snapshot.truncated = true;
                } else if let Ok(bytes) = read_file(&file, &meta, Access::Diff) {
                    budget = budget.saturating_sub(bytes.len());
                    item.binary = bytes.contains(&0) || std::str::from_utf8(&bytes).is_err();
                    if !item.binary {
                        item.added = bytes.split_inclusive(|&b| b == b'\n').count();
                    }
                }
            }
            changes.insert(path.to_owned(), item);
        } else if changes.get(path).is_some_and(|item| item.status == "D") {
            continue;
        }
        snapshot.files.push(path.to_string());
    }
    snapshot.files.sort();
    snapshot.files.dedup();
    snapshot.changes = changes.into_values().collect();
    snapshot.added = snapshot.changes.iter().map(|item| item.added).sum();
    snapshot.deleted = snapshot.changes.iter().map(|item| item.deleted).sum();
    Ok(snapshot)
}

fn scan_directory(snapshot: &mut Snapshot) -> Result<()> {
    let mut pending = vec![snapshot.root.clone()];
    let mut seen = 0;
    'scan: while let Some(dir) = pending.pop() {
        let entries = match fs::read_dir(&dir) {
            Ok(entries) => entries,
            Err(e) if dir == snapshot.root => return Err(e.into()),
            Err(_) => {
                snapshot.truncated = true;
                continue;
            }
        };
        for entry in entries.flatten() {
            seen += 1;
            if seen > MAX_FILES {
                snapshot.truncated = true;
                break 'scan;
            }
            let Ok(kind) = entry.file_type() else {
                continue;
            };
            let path = entry.path();
            if kind.is_dir() {
                if !matches!(
                    entry.file_name().to_str(),
                    Some(
                        ".git"
                            | ".local"
                            | ".venv"
                            | ".cache"
                            | ".idea"
                            | "node_modules"
                            | "target"
                            | "__pycache__"
                            | "dist"
                            | ".next"
                            | ".ssh"
                            | ".aws"
                            | ".gnupg"
                    )
                ) {
                    pending.push(path);
                }
            } else if kind.is_file()
                && entry.file_name() != ".git"
                && let Some(name) = path.strip_prefix(&snapshot.root)?.to_str()
            {
                snapshot
                    .files
                    .push(name.replace(std::path::MAIN_SEPARATOR, "/"));
            }
        }
    }
    snapshot.files.sort();
    Ok(())
}

pub(crate) fn sensitive(name: &str) -> bool {
    let name = name.to_ascii_lowercase();
    name.starts_with(".env")
        || name.starts_with("id_rsa")
        || name.starts_with("id_ecdsa")
        || name.starts_with("id_ed25519")
        || matches!(
            name.as_str(),
            ".git"
                | ".codex"
                | ".claude"
                | ".config"
                | ".docker"
                | ".ssh"
                | ".aws"
                | ".gnupg"
                | ".kube"
                | ".netrc"
                | ".npmrc"
                | ".pypirc"
                | ".git-credentials"
                | "auth.json"
                | "credentials"
                | "credentials.json"
        )
        || [".key", ".pem", ".p12", ".pfx"]
            .iter()
            .any(|ext| name.ends_with(ext))
}

// A missing file is valid for a deletion diff. Reject any symlink component,
// including parent directories and links to apparently safe in-project files.
fn checked(root: &Path, relative: &str, access: Access) -> Result<Option<(PathBuf, fs::Metadata)>> {
    let mut path = root.to_owned();
    ensure!(!relative.is_empty(), "文件路径不能为空");
    for part in Path::new(relative).components() {
        let Component::Normal(name) = part else {
            bail!("文件路径越界")
        };
        ensure!(!sensitive(&name.to_string_lossy()), "已阻止预览敏感文件");
        path.push(name);
        match fs::symlink_metadata(&path) {
            Ok(meta) => ensure!(!meta.is_symlink(), "已阻止预览符号链接"),
            Err(e) if e.kind() == ErrorKind::NotFound => (),
            Err(e) => return Err(e.into()),
        }
    }
    let meta = match fs::symlink_metadata(&path) {
        Ok(meta) => meta,
        Err(e) if e.kind() == ErrorKind::NotFound => return Ok(None),
        Err(e) => return Err(e.into()),
    };
    ensure!(meta.is_file(), "仅支持普通文件");
    access.check_size(meta.len())?;
    ensure!(path.canonicalize()?.starts_with(root), "文件路径越界");
    Ok(Some((path, meta)))
}

pub(crate) fn note_revision(root: &Path, relative: &str) -> Result<String> {
    revision(root, relative, Access::Diff)
}

// A race can adopt its preview. Keep the original per-file guard independent
// of the larger budget for browsing a single working-tree diff.
pub(crate) fn candidate_revision(root: &Path, relative: &str) -> Result<String> {
    revision(root, relative, Access::Text)
}

// Reuse preview guards even for metadata probes. Never follow a redirected root.
fn revision(root: &Path, relative: &str, access: Access) -> Result<String> {
    ensure!(root.canonicalize()? == root, "项目路径已变化");
    let Some((_, meta)) = checked(root, relative, access)? else {
        return Ok("missing".into());
    };
    let mtime = meta.modified()?.duration_since(std::time::UNIX_EPOCH)?;
    Ok(format!("{}:{}", mtime.as_nanos(), meta.len()))
}

pub(crate) fn source_text(root: &Path, relative: &str, budget: &mut usize) -> Option<String> {
    let (file, meta) = checked(root, relative, Access::Text).ok()??;
    if meta.len() > (*budget).min(128 * 1024) as u64 {
        return None;
    }
    let bytes = read_file(&file, &meta, Access::Text).ok()?;
    *budget = budget.saturating_sub(bytes.len());
    if bytes.contains(&0) {
        return None;
    }
    String::from_utf8(bytes).ok()
}

fn read_file(path: &Path, expected: &fs::Metadata, access: Access) -> Result<Vec<u8>> {
    let mut options = OpenOptions::new();
    // Confirm actual write access before allowing atomic replacement, even
    // if the directory is writable and the file belongs to another user.
    options.read(true).write(access == Access::Edit);
    #[cfg(unix)]
    {
        use std::os::unix::fs::OpenOptionsExt;
        options.custom_flags(libc::O_NOFOLLOW | libc::O_NONBLOCK);
    }
    let file = options.open(path)?;
    #[cfg(unix)]
    {
        use std::os::unix::fs::MetadataExt;
        let opened = file.metadata()?;
        ensure!(
            (expected.dev(), expected.ino()) == (opened.dev(), opened.ino()),
            "文件已变化，请刷新后重试"
        );
    }
    let mut bytes = Vec::with_capacity(expected.len() as usize);
    file.take(access.limit() + 1).read_to_end(&mut bytes)?;
    access.check_size(bytes.len() as u64)?;
    Ok(bytes)
}

fn read_text(path: &Path, meta: &fs::Metadata, access: Access) -> Result<String> {
    let bytes = read_file(path, meta, access)?;
    ensure!(!bytes.contains(&0), "二进制文件无法预览");
    String::from_utf8(bytes).context("仅支持 UTF-8 文本预览")
}

fn tracked_patch(root: &Path, relative: &str) -> Result<String> {
    // A deleted file can have an arbitrarily large HEAD blob. Stop reading
    // at the limit instead of collecting the entire patch before checking.
    let mut child = diff_command(root, &["--unified=3"])?
        .arg(relative)
        .stdout(Stdio::piped())
        .stderr(Stdio::null())
        .spawn()?;
    let mut bytes = Vec::new();
    let result = child
        .stdout
        .take()
        .context("无法读取变更")?
        .take(Access::Diff.limit() + 1)
        .read_to_end(&mut bytes);
    if result.is_err() || bytes.len() > MAX_DIFF_BYTES {
        let _ = child.kill();
    }
    let status = child.wait()?;
    result?;
    Access::Diff.check_size(bytes.len() as u64)?;
    ensure!(status.success(), "无法完整生成 Diff");
    String::from_utf8(bytes).context("Git 输出包含非 UTF-8 文件名或内容")
}

fn preview_patch(patch: &str) -> Result<String> {
    // A short credential can expand when replaced by a placeholder.
    let text = redact(patch);
    Access::Diff.check_size(text.len() as u64)?;
    Ok(text)
}

pub fn preview(root: &Path, relative: &str, diff: bool) -> Result<String> {
    let root = fs::canonicalize(root)?;
    let access = if diff { Access::Diff } else { Access::Text };
    let file = checked(&root, relative, access)?;
    if diff {
        ensure!(
            git_root(&root)?.as_deref() == Some(&root),
            "请选择 Git 工作区根目录"
        );
        // A deleted directory would otherwise expand to every path below it,
        // including files that did not individually pass the preview guards.
        if file.is_none() {
            let kind = run(git(&root).args(["cat-file", "-t", &format!("HEAD:{relative}")]))?;
            ensure!(kind.trim() == "blob", "仅支持单文件变更预览");
        }
        let patch = tracked_patch(&root, relative)?;
        if !patch.is_empty() {
            return preview_patch(&patch);
        }
        let untracked = run(git(&root).args([
            "ls-files",
            "--others",
            "--exclude-standard",
            "-z",
            "--",
            relative,
        ]))?;
        ensure!(!untracked.is_empty(), "当前文件没有未提交变更");
    }
    let (path, meta) = file.context("文件已删除或不存在")?;
    let text = read_text(&path, &meta, access)?;
    if !diff {
        return Ok(redact(&text));
    }
    let mut patch = format!("diff --git a/{relative} b/{relative}\n");
    #[cfg(unix)]
    let executable = {
        use std::os::unix::fs::PermissionsExt;
        meta.permissions().mode() & 0o111 != 0
    };
    #[cfg(not(unix))]
    let executable = false;
    patch += if executable {
        "new file mode 100755\n"
    } else {
        "new file mode 100644\n"
    };
    if !text.is_empty() {
        let count = text.split_inclusive('\n').count();
        patch += &format!("--- /dev/null\n+++ b/{relative}\n@@ -0,0 +1,{count} @@\n");
        let suffix = if text.ends_with('\n') {
            ""
        } else {
            "\n\\ No newline at end of file\n"
        };
        let extra = text.len() + count + suffix.len();
        Access::Diff.check_size((patch.len() + extra) as u64)?;
        patch.reserve(extra);
        for line in text.split_inclusive('\n') {
            patch.push('+');
            patch.push_str(line);
        }
        patch.push_str(suffix);
    }
    preview_patch(&patch)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn repository() -> Result<(tempfile::TempDir, PathBuf)> {
        let temp = tempfile::tempdir()?;
        let dir = temp.path().canonicalize()?.join("demo repo");
        fs::create_dir(&dir)?;
        run(git(&dir).args(["init", "-q", "-b", "main"]))?;
        Ok((temp, dir))
    }

    fn commit(root: &Path) -> Result<()> {
        run(git(root).args(["add", "-A"]))?;
        run(git(root).args([
            "-c",
            "user.email=stars@example.invalid",
            "-c",
            "user.name=Stars",
            "-c",
            "commit.gpgSign=false",
            "commit",
            "-qm",
            "fixture",
        ]))?;
        Ok(())
    }

    #[test]
    fn ordinary_directory_and_preview_guards() -> Result<()> {
        let temp = tempfile::tempdir()?;
        let root = temp.path().join("workspace");
        fs::create_dir_all(root.join("src"))?;
        fs::write(root.join("src/main.rs"), "fn main() {}\n")?;
        let state = inspect(&root)?;
        assert!(!state.is_git);
        assert_eq!(
            state.files,
            [Path::new("src").join("main.rs").to_string_lossy()]
        );
        assert_eq!(preview(&root, "src/main.rs", false)?, "fn main() {}\n");
        fs::write(root.join(".env.local"), "SECRET")?;
        fs::write(root.join("large"), vec![b'x'; MAX_BYTES + 1])?;
        fs::write(root.join("binary"), b"a\0b")?;
        fs::write(temp.path().join("outside"), "secret")?;
        for name in [
            "../outside",
            "/etc/hosts",
            ".env.local",
            ".git/config",
            "large",
            "binary",
        ] {
            assert!(preview(&root, name, false).is_err(), "{name}");
        }
        #[cfg(unix)]
        {
            use std::os::unix::fs::symlink;
            symlink("../outside", root.join("notes.txt"))?;
            symlink("..", root.join("assets"))?;
            assert!(preview(&root, "notes.txt", false).is_err());
            assert!(preview(&root, "assets/outside", false).is_err());
        }
        assert!(create_worktree(&root, "invalid").is_err());
        Ok(())
    }

    #[test]
    fn unborn_repository_includes_index_and_untracked() -> Result<()> {
        let (_temp, root) = repository()?;
        fs::write(root.join("one"), "a\nb\n")?;
        run(git(&root).args(["add", "one"]))?;
        fs::write(root.join("two"), "last line")?;
        let state = inspect(&root)?;
        assert_eq!(state.branch, "main");
        assert_eq!(state.added, 3);
        assert_eq!(state.changes[0].status, "A");
        assert_eq!(state.changes[1].status, "?");
        assert!(preview(&root, "one", true)?.contains("+a\n+b"));
        assert!(preview(&root, "two", true)?.contains("+last line"));
        fs::write(root.join("mixed.txt"), "one\r\ntwo\nthree")?;
        let patch = preview(&root, "mixed.txt", true)?;
        assert!(patch.ends_with("+one\r\n+two\n+three\n\\ No newline at end of file\n"));
        assert!(create_worktree(&root, "feat").is_err());
        Ok(())
    }

    #[test]
    fn wide_replacement_patch_keeps_both_complete_lines() -> Result<()> {
        let (_temp, root) = repository()?;
        let old = "文".repeat(100_000);
        let new = "字".repeat(100_000);
        fs::write(root.join("large.txt"), &old)?;
        commit(&root)?;
        fs::write(root.join("large.txt"), &new)?;
        let patch = preview(&root, "large.txt", true)?;
        assert!(patch.len() > MAX_BYTES);
        assert!(patch.lines().any(|s| s.strip_prefix('-') == Some(&old)));
        assert!(patch.lines().any(|s| s.strip_prefix('+') == Some(&new)));
        Ok(())
    }

    #[test]
    fn long_diffs_keep_the_final_row_and_reject_oversize_patches() -> Result<()> {
        let (_temp, root) = repository()?;
        let mut data = "0123456789\n".repeat(100_000);
        data.push_str("last\n");
        fs::write(root.join("lines.txt"), &data)?;
        assert!(preview(&root, "lines.txt", false).is_err());
        let patch = preview(&root, "lines.txt", true)?;
        assert!(patch.contains("@@ -0,0 +1,100001 @@"));
        assert!(patch.ends_with("+last\n"));
        commit(&root)?;
        data.push_str("end\n");
        fs::write(root.join("lines.txt"), &data)?;
        let patch = preview(&root, "lines.txt", true)?;
        assert!(patch.ends_with(" last\n+end\n"));
        assert_eq!(inspect(&root)?.added, 1);
        // The working file fits the read limit, but combining both sides
        // exceeds the patch limit. Never return a partial final hunk.
        fs::write(root.join("lines.txt"), "x".repeat(MAX_DIFF_BYTES / 2))?;
        let err = preview(&root, "lines.txt", true).unwrap_err();
        assert!(err.to_string().contains("2 MiB"));
        Ok(())
    }

    #[test]
    fn diff_includes_staged_and_unstaged_once_and_uses_literal_names() -> Result<()> {
        let (_temp, root) = repository()?;
        fs::write(root.join("b[1].txt"), "old\n")?;
        fs::write(root.join("b1.txt"), "remove\n")?;
        fs::write(root.join(".gitignore"), "*.cache\n")?;
        commit(&root)?;
        fs::write(root.join("b[1].txt"), "stage\n")?;
        run(git(&root).args(["add", "b[1].txt"]))?;
        fs::write(root.join("b[1].txt"), "new\nnow\n")?;
        fs::remove_file(root.join("b1.txt"))?;
        fs::write(root.join("新 文档.txt"), "added")?;
        fs::write(root.join("skip.cache"), "ignored")?;
        fs::write(root.join("bytes.dat"), b"\0\x01")?;
        let state = inspect(&root)?;
        assert_eq!((state.added, state.deleted), (3, 2));
        assert_eq!(state.changes.len(), 4);
        assert!(
            state
                .changes
                .iter()
                .any(|c| c.binary && c.path == "bytes.dat")
        );
        assert!(
            !state
                .files
                .iter()
                .any(|x| x == "b1.txt" || x == "skip.cache")
        );
        let patch = preview(&root, "b[1].txt", true)?;
        assert!(patch.contains("-old\n+new\n+now"));
        assert!(!patch.contains("remove") && !patch.contains("stage"));
        assert!(preview(&root, "b1.txt", true)?.contains("-remove"));
        assert!(preview(&root, "新 文档.txt", true)?.contains("+added"));
        assert!(preview(&root, "skip.cache", true).is_err());
        Ok(())
    }

    #[test]
    fn worktree_isolated_from_dirty_checkout_and_no_replacement() -> Result<()> {
        let (_temp, root) = repository()?;
        fs::write(root.join("notes"), "original")?;
        commit(&root)?;
        fs::write(root.join("notes"), "unsaved")?;
        for bad in ["", "../escape", "bad/name", "--force;rm", "wt/../next"] {
            assert!(create_worktree(&root, bad).is_err());
        }
        let tree = create_worktree(&root, "wt/feature-1")?;
        let data = crate::store::Store::directory()?;
        assert!(tree.path.starts_with(data.join("worktrees")));
        assert!(tree.path.ends_with("feature-1"));
        assert!(!root.with_file_name("demo repo-wt-feature-1").try_exists()?);
        assert_eq!(tree.branch, "wt/feature-1");
        assert_eq!(fs::read_to_string(tree.path.join("notes"))?, "original");
        assert_eq!(fs::read_to_string(root.join("notes"))?, "unsaved");
        assert!(create_worktree(&root, "feature-1").is_err());
        let state = inspect(&tree.path)?;
        assert_eq!(state.branch, tree.branch);
        assert_eq!(state.worktrees.len(), 2);
        assert!(state.changes.is_empty());
        Ok(())
    }

    #[test]
    fn same_named_checkouts_have_independent_worktree_directories() -> Result<()> {
        let (_a, first) = repository()?;
        let (_b, second) = repository()?;
        assert_eq!(first.file_name(), second.file_name());
        for root in [&first, &second] {
            fs::write(root.join("source"), root.to_string_lossy().as_bytes())?;
            commit(root)?;
        }
        let left = create_worktree(&first, "same")?;
        let right = create_worktree(&second, "same")?;
        assert_ne!(left.path.parent(), right.path.parent());
        assert_eq!(
            fs::read_to_string(left.path.join("source"))?,
            first.to_string_lossy()
        );
        assert_eq!(
            fs::read_to_string(right.path.join("source"))?,
            second.to_string_lossy()
        );
        assert!(!matches_worktree_path(&first, "same", &right.path)?);
        Ok(())
    }

    #[cfg(unix)]
    #[test]
    fn worktree_parent_symlinks_cannot_redirect_a_checkout() -> Result<()> {
        let (tmp, root) = repository()?;
        let data = tmp.path().canonicalize()?.join("data");
        let outside = tmp.path().canonicalize()?.join("outside");
        assert!(prepare_worktree_directory(&data, &root).is_err());
        fs::create_dir(&data)?;
        fs::create_dir(&outside)?;
        std::os::unix::fs::symlink(&outside, data.join("worktrees"))?;
        assert!(prepare_worktree_directory(&data, &root).is_err());
        assert!(outside.read_dir()?.next().is_none());
        fs::remove_file(data.join("worktrees"))?;
        fs::create_dir(data.join("worktrees"))?;
        std::os::unix::fs::symlink(&outside, data.join(worktree_directory(&root)?))?;
        assert!(prepare_worktree_directory(&data, &root).is_err());
        Ok(())
    }
}
