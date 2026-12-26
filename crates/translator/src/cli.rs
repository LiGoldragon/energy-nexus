//! What an Energy CLI knows besides its datom (vision:nexus-v1): one
//! configuration datom at `$XDG_CONFIG_HOME/nexus/energy-nexus.datom`
//! (`~/.config/nexus/energy-nexus.datom` when the variable is unset or
//! empty), `CliConfiguration.{ PlaceName }`, e.g. `{ main }`: the place first,
//! more as the CLI gains options. Every Energy CLI, `energy-nexus`,
//! `energy-nexus-meta` and `energy-pace`, reads the same file; no place is
//! ever typed. A configuration that is missing, cannot be read or names no
//! place is a typed refusal naming the file, and the CLI reaches nothing.
//!
//! `CliConfiguration` and `ConfigurationRefusal` are generated from
//! `ethos/cli.ethos`, a Library of the translator's.
pub use crate::generated::cli::{
    CliConfiguration, ConfigurationPath, ConfigurationRefusal, PlaceName, Reason, RefusedFile,
};
use crate::TextClienting;
use datom_codec::{Actualizing, Potential};
use energy_nexus_wire::Place;
use std::ffi::OsStr;
use std::path::PathBuf;

impl std::fmt::Display for ConfigurationRefusal {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        formatter.write_str(&crate::encode(self))
    }
}

/// The file an Energy CLI's configuration is read from.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ConfigurationFile {
    pub path: PathBuf,
}

impl ConfigurationFile {
    /// The Nexus the configuration is named after.
    pub const NEXUS_NAME: &'static str = "energy-nexus";

    /// `<configuration home>/nexus/energy-nexus.datom`: the configuration
    /// home is `XDG_CONFIG_HOME`, else, unset or empty, `<HOME>/.config`;
    /// either must be absolute.
    pub fn under(
        configuration_home: Option<&OsStr>,
        home: Option<&OsStr>,
    ) -> Result<Self, ConfigurationRefusal> {
        let configuration_home = configuration_home.filter(|directory| !directory.is_empty());
        let directory = match (configuration_home, home) {
            (Some(directory), _) => PathBuf::from(directory),
            (None, Some(home)) => PathBuf::from(home).join(".config"),
            (None, None) => {
                return Err(ConfigurationRefusal::Unlocated(
                    "neither XDG_CONFIG_HOME nor HOME is set".into(),
                ))
            }
        };
        if !directory.is_absolute() {
            return Err(ConfigurationRefusal::Unlocated(format!(
                "the configuration home {} is not absolute",
                directory.display()
            )));
        }
        Ok(Self {
            path: directory
                .join("nexus")
                .join(format!("{}.datom", Self::NEXUS_NAME)),
        })
    }

    /// The file this process's environment names.
    pub fn of_process() -> Result<Self, ConfigurationRefusal> {
        Self::under(
            std::env::var_os("XDG_CONFIG_HOME").as_deref(),
            std::env::var_os("HOME").as_deref(),
        )
    }

    /// The configuration the file holds; its place name is one path
    /// component.
    pub fn read(&self) -> Result<CliConfiguration, ConfigurationRefusal> {
        let path = self.path.to_string_lossy().into_owned();
        let source = match std::fs::read_to_string(&self.path) {
            Ok(source) => source,
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => {
                return Err(ConfigurationRefusal::Missing(path))
            }
            Err(error) => {
                return Err(ConfigurationRefusal::Unreadable(RefusedFile {
                    configuration_path: ConfigurationPath(path),
                    reason: Reason(error.to_string()),
                }))
            }
        };
        let configuration = Potential::<CliConfiguration>::from(source.trim())
            .actualize(&mut crate::budget())
            .map_err(|error| {
                ConfigurationRefusal::Invalid(RefusedFile {
                    configuration_path: ConfigurationPath(path.clone()),
                    reason: Reason(format!("{error:?}")),
                })
            })?;
        let name = &configuration.place_name.0;
        if name.is_empty() || name == "." || name == ".." || name.contains('/') {
            return Err(ConfigurationRefusal::Invalid(RefusedFile {
                configuration_path: ConfigurationPath(path),
                reason: Reason(format!("{name:?} is not a place name")),
            }));
        }
        Ok(configuration)
    }
}

/// The place an Energy CLI reaches: its configuration's, under the standard
/// XDG roots.
pub trait ConfiguredPlace: Sized {
    fn configured() -> Result<Self, String>;
}

impl ConfiguredPlace for Place {
    fn configured() -> Result<Self, String> {
        let configuration = ConfigurationFile::of_process()
            .and_then(|file| file.read())
            .map_err(|refusal| refusal.to_string())?;
        Place::resolve(energy_nexus_wire::PlaceName(configuration.place_name.0))
    }
}

/// The place the CLI's configuration names; the CLI ends with the refusal when
/// it names none.
pub fn configured_place() -> Place {
    Place::configured().unwrap_or_else(|refusal| {
        eprintln!("{refusal}");
        std::process::exit(2)
    })
}

/// A CLI of one datom: it is sent to the place's translator, and each answer
/// is printed as it comes.
pub fn text_client(name: &str, meta: bool) {
    let arguments: Vec<String> = std::env::args().skip(1).collect();
    let [text] = arguments.as_slice() else {
        eprintln!("usage: {name} '<datom>'; the place is read from $XDG_CONFIG_HOME/nexus/energy-nexus.datom");
        std::process::exit(2)
    };
    let answered = configured_place().request(text, meta, |answer| println!("{answer}"));
    if let Err(error) = answered {
        eprintln!("{error}");
        std::process::exit(1)
    }
}

#[cfg(test)]
mod tests {
    use super::{CliConfiguration, ConfigurationFile, ConfigurationRefusal, PlaceName};
    use std::ffi::OsStr;
    use std::path::Path;

    #[test]
    fn the_configuration_lies_under_the_configuration_home_else_under_home() {
        assert_eq!(
            ConfigurationFile::under(Some(OsStr::new("/c")), Some(OsStr::new("/home/li")))
                .unwrap()
                .path,
            Path::new("/c/nexus/energy-nexus.datom")
        );
        for unset in [None, Some(OsStr::new(""))] {
            assert_eq!(
                ConfigurationFile::under(unset, Some(OsStr::new("/home/li")))
                    .unwrap()
                    .path,
                Path::new("/home/li/.config/nexus/energy-nexus.datom")
            );
        }
        for (configuration_home, home) in [
            (None, None),
            (Some(OsStr::new("c")), Some(OsStr::new("/home/li"))),
        ] {
            assert!(matches!(
                ConfigurationFile::under(configuration_home, home),
                Err(ConfigurationRefusal::Unlocated(_))
            ));
        }
    }

    #[test]
    fn the_configuration_names_the_place_and_a_bad_one_is_refused_naming_its_path() {
        let directory = tempfile::tempdir().unwrap();
        std::fs::create_dir(directory.path().join("nexus")).unwrap();
        let file = ConfigurationFile::under(Some(directory.path().as_os_str()), None).unwrap();
        let path = file.path.to_string_lossy().into_owned();
        assert_eq!(
            file.read(),
            Err(ConfigurationRefusal::Missing(path.clone()))
        );
        let printed = ConfigurationRefusal::Missing(path.clone()).to_string();
        assert!(
            printed.starts_with("Missing.") && printed.contains(&path),
            "{printed}"
        );
        std::fs::write(&file.path, "{ main }\n").unwrap();
        assert_eq!(
            file.read(),
            Ok(CliConfiguration {
                place_name: PlaceName("main".into())
            })
        );
        for invalid in ["{ main next }", "{ «..» }", "{ }", ""] {
            std::fs::write(&file.path, invalid).unwrap();
            assert!(
                matches!(file.read(), Err(ConfigurationRefusal::Invalid(refused)) if refused.configuration_path.0 == path),
                "{invalid:?}: {:?}",
                file.read()
            );
        }
        std::fs::remove_file(&file.path).unwrap();
        std::fs::create_dir(&file.path).unwrap();
        assert!(matches!(
            file.read(),
            Err(ConfigurationRefusal::Unreadable(refused)) if refused.configuration_path.0 == path
        ));
    }
}
