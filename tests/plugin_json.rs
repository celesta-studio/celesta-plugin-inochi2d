//! plugin.json's `celesta` range, which scripts/package.mts writes into the
//! manifest as it is, read with the crate Celesta reads it with: a range
//! Celesta cannot read makes it skip the plugin, and the registry refuses it.

#[test]
fn the_celesta_range_is_one_celesta_reads() {
    let path = concat!(env!("CARGO_MANIFEST_DIR"), "/plugin.json");
    let source: serde_json::Value =
        serde_json::from_str(&std::fs::read_to_string(path).expect("plugin.json is readable"))
            .expect("plugin.json is JSON");
    let range = source["celesta"]
        .as_str()
        .expect("plugin.json gives celesta, a string");
    if let Err(error) = semver::VersionReq::parse(range) {
        panic!("plugin.json's celesta, {range:?}, is not a version range Celesta reads: {error}");
    }
}
