/// `energy-nexus-meta '<datom>'`: the datom and nothing else; the place is
/// the configuration's, `$XDG_CONFIG_HOME/nexus/energy-nexus.datom`.
fn main() {
    energy_nexus_translator::cli::text_client("energy-nexus-meta", true)
}
