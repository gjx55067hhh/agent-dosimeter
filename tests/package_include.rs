//! The crate produced by `cargo package` must contain the committed demo
//! outputs that `committed_demo_outputs_match_current_binary` reads, plus the
//! release spec, changelog and visual assets. The test fails loudly when they
//! are missing instead of skipping.

use std::path::Path;

fn manifest_dir() -> &'static Path {
    Path::new(env!("CARGO_MANIFEST_DIR"))
}

#[test]
fn committed_demo_outputs_are_present_next_to_the_tests() {
    let demo = manifest_dir().join("evidence/demo-outputs");
    assert!(
        demo.join("demo-output.txt").is_file(),
        "evidence/demo-outputs/demo-output.txt is missing from this source tree; \
         the crate package must include evidence/demo-outputs"
    );
    assert!(demo.join("dosimeter.toml").is_file());
}

#[test]
fn release_spec_changelog_and_assets_are_present() {
    for rel in [
        "FINAL_RELEASE_SPEC.md",
        "CHANGELOG.md",
        "assets/banner.png",
        "assets/social-preview.png",
    ] {
        assert!(
            manifest_dir().join(rel).is_file(),
            "{rel} is missing from this source tree; the crate package must include it"
        );
    }
}

#[test]
fn cargo_include_lists_demo_outputs_spec_changelog_and_assets() {
    let toml = std::fs::read_to_string(manifest_dir().join("Cargo.toml")).unwrap();
    let include = toml
        .split("include = [")
        .nth(1)
        .and_then(|s| s.split(']').next())
        .expect("Cargo.toml has an include list");
    for needle in [
        "/evidence/demo-outputs/**",
        "/FINAL_RELEASE_SPEC.md",
        "/CHANGELOG.md",
        "/assets/**",
    ] {
        assert!(
            include.contains(needle),
            "Cargo.toml include lacks {needle}"
        );
    }
}
