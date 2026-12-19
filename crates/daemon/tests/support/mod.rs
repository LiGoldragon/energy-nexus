use std::ffi::OsString;
use std::os::unix::ffi::OsStringExt;
use std::path::{Path, PathBuf};
use std::process::Command;

/// Execute the checked-in script via a per-test link. The log is written
/// next to the link, not into the shared fixture directory.
pub struct CodexFixture {
    pub program: PathBuf,
    pub log: PathBuf,
}

impl CodexFixture {
    pub fn at(directory: &Path) -> Self {
        let program = directory.join("codex.sh");
        let script = Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures/codex.sh");
        std::os::unix::fs::symlink(script, &program).unwrap();
        let output = Command::new(&program).arg("log-path").output().unwrap();
        assert!(output.status.success());
        let log = PathBuf::from(OsString::from_vec(output.stdout));
        Self { program, log }
    }
}
