//! Dev tool: `cargo run --example summarise -- meta.json` prints package summaries.
fn main() {
    let path = std::env::args().nth(1).expect("path to helper JSON");
    let m: supermorph::metadata::BundleMetadata =
        serde_json::from_str(&std::fs::read_to_string(path).unwrap()).unwrap();
    for s in supermorph::metadata::package_summaries(&m.patches) {
        let top: Vec<_> = s
            .versions
            .iter()
            .take(4)
            .map(|v| {
                format!(
                    "{}{}({})",
                    v.version,
                    if v.experimental { "*" } else { "" },
                    v.patch_count
                )
            })
            .collect();
        println!(
            "{} [{}] patches={} recommended={:?} versions={}",
            s.name.unwrap_or_default(),
            s.package_name,
            s.patch_count,
            s.recommended_version,
            top.join(" ")
        );
    }
}
