//! The generated CLI configuration preserves the hand-written text forms.
use datom_codec::{Actualizing, Datomizable, Potential};
use energy_nexus_translator::cli::{
    CliConfiguration, ConfigurationPath, ConfigurationRefusal, PlaceName, Reason, RefusedFile,
};
use protos::{Protosizable, Textualizable};

#[derive(datom_codec::Datomizable, datom_codec::Compositional, Clone, Debug, PartialEq, Eq)]
pub struct HandCliConfiguration {
    pub place_name: String,
}
#[derive(datom_codec::Datomizable, datom_codec::Compositional, Clone, Debug, PartialEq, Eq)]
pub enum HandConfigurationRefusal {
    Unlocated(String),
    Missing(String),
    Unreadable { path: String, reason: String },
    Invalid { path: String, reason: String },
}

fn text<T: Datomizable>(value: &T) -> String {
    value.datomize(Vec::new()).protosize().textualize()
}
fn budget() -> datom_codec::Budget {
    datom_codec::Budget {
        remaining: 65_536,
        reader: protos::ReaderBudget::try_from(65_536).unwrap(),
        depth: 0,
        maximum_depth: 64,
    }
}

#[test]
fn the_cli_configuration_and_its_refusals_read_and_print_as_the_hand_ones() {
    let hand = HandCliConfiguration {
        place_name: "main".into(),
    };
    let generated = CliConfiguration {
        place_name: PlaceName("main".into()),
    };
    assert_eq!(text(&hand), text(&generated));
    assert_eq!(text(&generated), "{ main }");
    assert_eq!(
        Potential::<CliConfiguration>::from("{ main }")
            .actualize(&mut budget())
            .unwrap(),
        generated
    );
    let refused = |path: &str, reason: &str| RefusedFile {
        configuration_path: ConfigurationPath(path.into()),
        reason: Reason(reason.into()),
    };
    for (hand, generated) in [
        (
            HandConfigurationRefusal::Unlocated("neither XDG_CONFIG_HOME nor HOME is set".into()),
            ConfigurationRefusal::Unlocated("neither XDG_CONFIG_HOME nor HOME is set".into()),
        ),
        (
            HandConfigurationRefusal::Missing("/c/nexus/energy-nexus.datom".into()),
            ConfigurationRefusal::Missing("/c/nexus/energy-nexus.datom".into()),
        ),
        (
            HandConfigurationRefusal::Unreadable {
                path: "/c/nexus/energy-nexus.datom".into(),
                reason: "Is a directory (os error 21)".into(),
            },
            ConfigurationRefusal::Unreadable(refused(
                "/c/nexus/energy-nexus.datom",
                "Is a directory (os error 21)",
            )),
        ),
        (
            HandConfigurationRefusal::Invalid {
                path: "/c/nexus/energy-nexus.datom".into(),
                reason: "\"..\" is not a place name".into(),
            },
            ConfigurationRefusal::Invalid(refused(
                "/c/nexus/energy-nexus.datom",
                "\"..\" is not a place name",
            )),
        ),
    ] {
        assert_eq!(text(&hand), text(&generated));
        assert_eq!(generated.to_string(), text(&hand));
    }
}
