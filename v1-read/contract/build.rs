use ethos_zero::{Actualizing, File, Potential, WordFields};
use std::{fs, path::PathBuf};

fn main() {
    let root = PathBuf::from(std::env::var_os("CARGO_MANIFEST_DIR").expect("manifest"));
    for name in ["ordinary", "records", "emission"] {
        let schema = format!("ethos/{name}.ethos");
        let rust = format!("src/generated/{name}.rs");
        for path in [&schema, &rust] {
            println!("cargo:rerun-if-changed={path}");
        }
        let source =
            fs::read_to_string(root.join(&schema)).unwrap_or_else(|e| panic!("{schema}: {e}"));
        let file = Potential::<File>::from(source)
            .actualize()
            .unwrap_or_else(|e| panic!("{schema}: {e:?}"));
        let generated = file
            .generate_with_words(WordFields::Closed)
            .unwrap_or_else(|e| panic!("{schema}: {e:?}"));
        assert_eq!(
            generated,
            fs::read_to_string(root.join(&rust)).unwrap_or_else(|e| panic!("{rust}: {e}")),
            "{rust} must be generated from {schema}"
        );
    }
}
