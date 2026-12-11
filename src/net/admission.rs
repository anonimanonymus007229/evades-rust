//! Process-local admission scoped to the native session-cache directory.
use std::{
    collections::HashSet,
    path::{Component, Path, PathBuf},
    sync::{Mutex, OnceLock},
};

const MAX_SCOPES: usize = 32;

fn registry() -> &'static Mutex<HashSet<PathBuf>> {
    static ACTIVE: OnceLock<Mutex<HashSet<PathBuf>>> = OnceLock::new();
    ACTIVE.get_or_init(Mutex::default)
}

// Resolve existing prefixes before processing `..`: collapsing parents first
// would misidentify Unix symlink/../cache paths. Missing prefixes remain lexical.
// Never include paths in diagnostics: callers may use private profile names.
fn scope(path: &Path) -> Result<PathBuf, String> {
    // Ordinary Win32 I/O collapses parents before traversing junctions. Match
    // that expansion; Unix instead resolves symlinks before consuming parents.
    #[cfg(windows)]
    let absolute = {
        if matches!(path.components().next(), Some(Component::Prefix(prefix)) if prefix.kind().is_verbatim())
            && path.components().any(|c| c == Component::ParentDir)
        {
            return Err("Cannot resolve network cache scope".into());
        }
        std::path::absolute(path).map_err(|_| "Cannot resolve network cache scope")?
    };
    #[cfg(not(windows))]
    let absolute = if path.is_absolute() {
        path.to_path_buf()
    } else {
        // Drive-relative and root-relative Windows paths depend on hidden
        // per-drive state. Reject rather than assign an incorrect cache scope.
        if path.has_root() || matches!(path.components().next(), Some(Component::Prefix(_))) {
            return Err("Cannot resolve network cache scope".into());
        }
        std::env::current_dir()
            .map_err(|_| "Cannot resolve network cache scope")?
            .join(path)
    };
    let mut key = PathBuf::new();
    for component in absolute.components() {
        match component {
            Component::CurDir => continue,
            Component::ParentDir => {
                key.pop();
            }
            other => key.push(other.as_os_str()),
        }
        // A Windows prefix alone (C:) is not yet an absolute path.
        if !key.is_absolute() {
            continue;
        }
        match key.canonicalize() {
            Ok(resolved) => key = resolved,
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => {}
            Err(_) => return Err("Cannot resolve network cache scope".into()),
        }
    }
    // Normal Windows cache paths are case-insensitive, including missing suffixes.
    #[cfg(windows)]
    if let Some(text) = key.to_str() {
        key = PathBuf::from(text.to_lowercase());
    }
    Ok(key)
}

pub(super) struct Admission(PathBuf);
impl Admission {
    pub(super) fn acquire(directory: &Path) -> Result<Self, String> {
        let key = scope(directory)?;
        let mut active = registry().lock().unwrap_or_else(|e| e.into_inner());
        register(&mut active, &key)?;
        Ok(Self(key))
    }
}
fn register(active: &mut HashSet<PathBuf>, key: &Path) -> Result<(), String> {
    if active.contains(key) {
        return Err("network worker still active".into());
    }
    if active.len() >= MAX_SCOPES {
        return Err("network session limit reached".into());
    }
    active.insert(key.to_path_buf());
    Ok(())
}
impl Drop for Admission {
    fn drop(&mut self) {
        registry()
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .remove(&self.0);
    }
}

#[cfg(test)]
pub(super) fn active(directory: &Path) -> bool {
    let key = scope(directory).expect("synthetic cache scope");
    registry()
        .lock()
        .unwrap_or_else(|e| e.into_inner())
        .contains(&key)
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn admission_limit_is_bounded_and_diagnostics_are_fixed() {
        // Local registry keeps this test independent of concurrently running workers.
        let mut active = HashSet::new();
        for i in 0..MAX_SCOPES {
            register(&mut active, Path::new(&format!("scope-{i}"))).unwrap();
        }
        assert_eq!(
            register(&mut active, Path::new("private-scope")).unwrap_err(),
            "network session limit reached"
        );
        assert_eq!(
            register(&mut active, Path::new("scope-0")).unwrap_err(),
            "network worker still active"
        );
        assert_eq!(active.len(), MAX_SCOPES);
    }
    #[test]
    fn lexical_and_missing_parent_aliases_share_admission() {
        let dir = tempfile::tempdir().unwrap();
        let first = dir.path().join("missing").join("cache");
        let alias = dir
            .path()
            .join("missing")
            .join("unused")
            .join("..")
            .join("cache");
        let guard = Admission::acquire(&first).unwrap();
        assert!(Admission::acquire(&alias).is_err());
        std::fs::create_dir_all(&first).unwrap();
        assert!(Admission::acquire(&first).is_err());
        drop(guard);
        assert!(Admission::acquire(&alias).is_ok());
    }
    #[cfg(windows)]
    #[test]
    fn windows_case_aliases_share_admission() {
        let dir = tempfile::tempdir().unwrap();
        let first = dir.path().join("SyntheticCache");
        let alias = dir.path().join("syntheticcache");
        let _guard = Admission::acquire(&first).unwrap();
        assert!(Admission::acquire(&alias).is_err());
    }
    #[cfg(unix)]
    #[test]
    fn existing_symlink_parent_aliases_share_admission() {
        let dir = tempfile::tempdir().unwrap();
        let target = dir.path().join("target");
        std::fs::create_dir(&target).unwrap();
        let alias = dir.path().join("alias");
        std::os::unix::fs::symlink(&target, &alias).unwrap();
        let _guard = Admission::acquire(&target.join("missing")).unwrap();
        assert!(Admission::acquire(&alias.join("missing")).is_err());
    }
    #[cfg(unix)]
    #[test]
    fn symlink_then_parent_uses_target_parent_not_lexical_parent() {
        let dir = tempfile::tempdir().unwrap();
        let target = dir.path().join("nested").join("target");
        std::fs::create_dir_all(&target).unwrap();
        let link = dir.path().join("link");
        std::os::unix::fs::symlink(&target, &link).unwrap();
        let actual = dir.path().join("nested").join("cache");
        let through_link = link.join("..").join("cache");
        let _guard = Admission::acquire(&actual).unwrap();
        assert!(Admission::acquire(&through_link).is_err());
        // The former lexical-first implementation incorrectly reserved this path.
        assert!(Admission::acquire(&dir.path().join("cache")).is_ok());
    }
    #[cfg(windows)]
    #[test]
    fn existing_junction_parent_aliases_share_admission() {
        let dir = tempfile::tempdir().unwrap();
        let target = dir.path().join("target");
        std::fs::create_dir(&target).unwrap();
        let alias = dir.path().join("alias");
        // Directory junction creation does not require symlink developer privileges.
        let status = std::process::Command::new("cmd")
            .args(["/D", "/C", "mklink", "/J"])
            .arg(&alias)
            .arg(&target)
            .output()
            .unwrap();
        assert!(
            status.status.success(),
            "synthetic junction creation failed"
        );
        let _guard = Admission::acquire(&target.join("missing")).unwrap();
        assert!(Admission::acquire(&alias.join("missing")).is_err());
        // Normal Win32 I/O consumes .. lexically, before junction traversal.
        let lexical_cache = dir.path().join("cache");
        let _lexical_guard = Admission::acquire(&lexical_cache).unwrap();
        assert!(Admission::acquire(&alias.join("..").join("cache")).is_err());
        assert!(Admission::acquire(&target.join("cache")).is_ok());
        let verbatim = alias.canonicalize().unwrap().join("..").join("cache");
        assert!(scope(&verbatim).is_err());
        std::fs::remove_dir(alias).unwrap();
    }
}
