//! Full, unmodified local text for the editor. Never write a redacted preview.
use super::{Access, MAX_BYTES, checked, read_text};
use anyhow::{Context, Result, ensure};
use std::{
    fs,
    io::Write,
    path::{Path, PathBuf},
    sync::Mutex,
};

const CHANGED: &str = "文件已在外部更改，请重新打开";
const READ_ONLY: &str = "文件为只读，无法编辑";
const SENSITIVE: &str = "含敏感信息的文本无法编辑";

fn target(root: &Path, relative: &str) -> Result<(PathBuf, fs::Metadata)> {
    // The project snapshot stores the canonical root. Reject a directory
    // replaced by a symlink between opening the project and saving an edit.
    ensure!(root.canonicalize()? == root, "项目路径已变化");
    let (path, meta) = checked(root, relative, Access::Edit)?.context(CHANGED)?;
    ensure!(!meta.permissions().readonly(), READ_ONLY);
    #[cfg(unix)]
    {
        use std::os::unix::fs::MetadataExt;
        // Atomic replacement would silently detach a hard-linked alias.
        ensure!(meta.nlink() == 1, READ_ONLY);
    }
    Ok((path, meta))
}

pub(crate) fn editable_text(root: &Path, relative: &str) -> Result<String> {
    let (path, meta) = target(root, relative)?;
    let text = read_text(&path, &meta, Access::Edit)?;
    ensure!(!crate::redaction::sensitive(&text), SENSITIVE);
    Ok(text)
}

/// Both strings include their original byte order mark and line endings.
/// A failed save leaves the editor's baseline and the file untouched.
pub(crate) fn save_text(
    root: &Path,
    relative: &str,
    original: &str,
    replacement: &str,
) -> Result<()> {
    ensure!(replacement.len() <= MAX_BYTES, "文件超过 512 KiB，无法保存");
    ensure!(!replacement.contains('\0'), "文本不能包含空字符");
    ensure!(!crate::redaction::sensitive(replacement), SENSITIVE);
    let (path, meta) = target(root, relative)?;
    let current = read_text(&path, &meta, Access::Edit)?;
    ensure!(current == original, CHANGED);
    ensure!(!crate::redaction::sensitive(&current), SENSITIVE);
    if current == replacement {
        return Ok(());
    }

    let mut pending = tempfile::NamedTempFile::new_in(path.parent().context("文件路径越界")?)?;
    pending.write_all(replacement.as_bytes())?;
    pending.as_file().set_permissions(meta.permissions())?;
    pending.as_file().sync_all()?;

    // Serialize the final comparison and rename across this application's
    // windows. Compare bytes even when size and timestamp stayed the same.
    static COMMIT: Mutex<()> = Mutex::new(());
    let _guard = COMMIT.lock().unwrap_or_else(|e| e.into_inner());
    let (_, latest) = target(root, relative)?;
    ensure!(
        latest.permissions() == meta.permissions()
            && read_text(&path, &latest, Access::Edit)? == original,
        CHANGED
    );
    pending.persist(path)?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn save_keeps_exact_utf8_endings_and_executable_permissions() -> Result<()> {
        let temp = tempfile::tempdir()?;
        let root = temp.path().canonicalize()?;
        let file = root.join("script.sh");
        let initial = "\u{feff}echo 文\r\n\nlast";
        let updated = "\u{feff}echo 文本\r\n\nlast";
        fs::write(&file, initial)?;
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            fs::set_permissions(&file, fs::Permissions::from_mode(0o751))?;
        }
        let permissions = file.metadata()?.permissions();
        let loaded = editable_text(&root, "script.sh")?;
        assert_eq!(loaded, initial);
        save_text(&root, "script.sh", &loaded, updated)?;
        assert_eq!(file.metadata()?.permissions(), permissions);
        assert_eq!(fs::read_to_string(&file)?, updated);
        save_text(&root, "script.sh", updated, "")?;
        assert!(editable_text(&root, "script.sh")?.is_empty());
        save_text(&root, "script.sh", "", "\r\n")?;
        assert_eq!(fs::read(&file)?, b"\r\n");
        Ok(())
    }

    #[test]
    fn save_never_recreates_a_deleted_file_or_overwrites_newer_text() -> Result<()> {
        let temp = tempfile::tempdir()?;
        let root = temp.path().canonicalize()?;
        let file = root.join("document");
        fs::write(&file, "one")?;
        let before = editable_text(&root, "document")?;
        fs::write(&file, "two")?;
        assert!(save_text(&root, "document", &before, "edit").is_err());
        assert_eq!(fs::read_to_string(&file)?, "two");
        fs::remove_file(&file)?;
        assert!(save_text(&root, "document", &before, "edit").is_err());
        assert!(!file.exists());
        Ok(())
    }

    #[test]
    fn concurrent_saves_from_the_same_baseline_have_one_winner() -> Result<()> {
        let temp = tempfile::tempdir()?;
        let root = temp.path().canonicalize()?;
        let file = root.join("doc");
        fs::write(&file, "base")?;
        let edits = ["first", "second"];
        let results = std::thread::scope(|s| {
            let saves = edits.map(|text| s.spawn(|| save_text(&root, "doc", "base", text)));
            saves.map(|job| job.join().unwrap().is_ok())
        });
        assert_ne!(results[0], results[1]);
        assert_eq!(fs::read_to_string(&file)?, edits[usize::from(results[1])]);
        assert_eq!(fs::read_dir(&root)?.count(), 1);
        Ok(())
    }

    #[test]
    fn edit_blocks_sensitive_paths_redactions_and_invalid_data() -> Result<()> {
        let temp = tempfile::tempdir()?;
        let root = temp.path().canonicalize()?.join("workspace");
        fs::create_dir(&root)?;
        let secret = "api_key=example\n";
        for (path, content) in [
            (".env.local", "config"),
            ("../outside", "other"),
            ("bin", "x\0z"),
            ("masked", secret),
        ] {
            fs::write(root.join(path), content)?;
            assert!(editable_text(&root, path).is_err(), "{path}");
            assert!(save_text(&root, path, content, "new").is_err(), "{path}");
            assert_eq!(fs::read_to_string(root.join(path))?, content);
        }
        let masked = crate::projects::preview(&root, "masked", false)?;
        assert_ne!(masked, secret);
        assert!(save_text(&root, "masked", &masked, "new").is_err());
        assert_eq!(fs::read_to_string(root.join("masked"))?, secret);
        let file = root.join("doc");
        fs::write(&file, [0xff])?;
        assert!(editable_text(&root, "doc").is_err());
        fs::write(&file, "safe")?;
        for invalid in [secret, "a\0b", &"x".repeat(MAX_BYTES + 1)] {
            assert!(save_text(&root, "doc", "safe", invalid).is_err());
            assert_eq!(fs::read_to_string(&file)?, "safe");
        }
        Ok(())
    }

    #[cfg(unix)]
    #[test]
    fn save_rechecks_read_only_files_and_redirected_paths() -> Result<()> {
        use std::os::unix::fs::{PermissionsExt, symlink};
        let temp = tempfile::tempdir()?;
        let root = temp.path().canonicalize()?.join("workspace");
        fs::create_dir_all(root.join("src"))?;
        let file = root.join("src/code");
        let other = root.with_file_name("other");
        fs::write(&file, "base")?;
        fs::write(&other, "base")?;
        let check = || -> Result<()> {
            assert!(editable_text(&root, "src/code").is_err());
            assert!(save_text(&root, "src/code", "base", "edit").is_err());
            assert_eq!(fs::read_to_string(&file)?, "base");
            Ok(())
        };
        fs::set_permissions(&file, fs::Permissions::from_mode(0o444))?;
        check()?;
        fs::remove_file(&file)?;
        fs::hard_link(&other, &file)?;
        check()?;
        fs::remove_file(&file)?;
        symlink(&other, &file)?;
        check()?;
        fs::remove_file(&file)?;
        fs::write(&file, "base")?;
        let moved = root.join("renamed");
        fs::rename(root.join("src"), &moved)?;
        symlink(&moved, root.join("src"))?;
        check()?;
        let renamed = root.with_file_name("new-root");
        fs::rename(&root, &renamed)?;
        symlink(&renamed, &root)?;
        assert!(save_text(&root, "renamed/code", "base", "edit").is_err());
        assert_eq!(fs::read_to_string(renamed.join("renamed/code"))?, "base");
        Ok(())
    }
}
