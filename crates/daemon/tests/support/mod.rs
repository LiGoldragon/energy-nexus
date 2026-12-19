use std::path::{Path, PathBuf};

/// Execute the checked-in script via a per-test link. The log is written
/// next to the link, not into the shared fixture directory.
pub struct CodexFixture {
    pub program: PathBuf,
    pub log: PathBuf,
}

impl CodexFixture {
    pub fn at(directory: &Path) -> Self {
        let program = directory.join("codex");
        let log = program.with_extension("log");
        let script = Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures/codex.sh");
        std::os::unix::fs::symlink(script, &program).unwrap();
        Self { program, log }
    }
}
