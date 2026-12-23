//! Path confinement for editable configuration files.

use std::path::{Path, PathBuf};

use crate::constants::ALLOWED_CONFIG_FILES;

use super::EditRejected;

/// Resolve a documented config file inside the project root, canonically.
pub fn resolve_config_target(
    project_dir: &Path,
    relative: Option<&str>,
) -> Result<PathBuf, EditRejected> {
    let name = relative.map(str::trim).unwrap_or("");
    if name.is_empty() {
        return Err(EditRejected::new(
            400,
            "A configuration file name is required.",
        ));
    }
    if name.contains('\0') {
        return Err(EditRejected::new(400, "The path contains a NUL byte."));
    }
    let raw = Path::new(name);
    if raw.is_absolute() {
        return Err(EditRejected::new(400, "Absolute paths are not allowed."));
    }
    let parts: Vec<_> = raw
        .components()
        .map(|c| c.as_os_str().to_string_lossy().into_owned())
        .collect();
    if parts.len() != 1 || parts[0] != name || parts.iter().any(|p| p == "..") {
        return Err(EditRejected::new(
            400,
            "Only a documented configuration file name in the project root is allowed.",
        ));
    }
    if !ALLOWED_CONFIG_FILES.contains(&name) {
        return Err(EditRejected::new(
            400,
            format!("Only {} may be edited.", ALLOWED_CONFIG_FILES.join(", ")),
        ));
    }
    let root = project_dir
        .canonicalize()
        .map_err(|e| EditRejected::new(400, format!("Project directory error: {e}")))?;
    let target = root.join(name);
    if target
        .symlink_metadata()
        .map(|m| m.file_type().is_symlink())
        .unwrap_or(false)
    {
        return Err(EditRejected::new(400, "Symbolic links are not editable."));
    }
    let resolved = if target.exists() {
        target
            .canonicalize()
            .map_err(|e| EditRejected::new(400, format!("Path resolve error: {e}")))?
    } else {
        root.join(name)
    };
    let parent = resolved
        .parent()
        .ok_or_else(|| EditRejected::new(400, "The path escapes the project directory."))?;
    if parent != root.as_path() || !resolved.starts_with(&root) {
        return Err(EditRejected::new(
            400,
            "The path escapes the project directory.",
        ));
    }
    Ok(resolved)
}
