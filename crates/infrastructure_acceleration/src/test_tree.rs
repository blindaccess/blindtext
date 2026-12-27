//! A throwaway directory tree that stands in for `/proc` and `/sys` in tests.

#![allow(clippy::unwrap_used)]

use std::fs;
use std::path::Path;

/// Root of a fake file system, removed when dropped.
pub(crate) struct TestTree(tempfile::TempDir);

impl TestTree {
    // Creates an empty, unique root for one test.
    pub(crate) fn new(label: &str) -> Self {
        Self(tempfile::Builder::new().prefix(label).tempdir().unwrap())
    }

    pub(crate) fn root(&self) -> &Path {
        self.0.path()
    }

    // Writes a file, creating its parent directories.
    pub(crate) fn write(&self, relative: &str, contents: &str) {
        let path = self.root().join(relative);
        fs::create_dir_all(path.parent().unwrap()).unwrap();
        fs::write(path, contents).unwrap();
    }

    // Creates a symbolic link, as sysfs does for a device's driver.
    pub(crate) fn link(&self, relative: &str, target: &str) {
        let path = self.root().join(relative);
        fs::create_dir_all(path.parent().unwrap()).unwrap();
        std::os::unix::fs::symlink(target, path).unwrap();
    }
}
