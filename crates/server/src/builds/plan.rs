//! Turns a profile's resolved selection into what morphe-desktop runs:
//! which patches are on, their option values, and the options file.

use std::collections::{BTreeMap, BTreeSet, HashMap};
use std::path::PathBuf;

use serde::{Deserialize, Serialize};
use serde_json::{Map, Value, json};
use ts_rs::TS;

use crate::{
    metadata::{OptionKind, PatchInfo},
    selection::{
        ProfileSelection,
        rules::{PatchState, marker_id, referenced_files},
    },
};

/// Patches of one source, as the selection resolved them.
pub struct SourcePatches<'a> {
    pub source_id: i64,
    pub patches: &'a [PatchState],
}

/// One patch that will be applied.
#[derive(Debug, Clone, Serialize, Deserialize, TS)]
#[ts(export)]
pub struct PlannedPatch {
    pub source_id: i64,
    pub name: String,
    /// Every option value, defaults included.
    #[ts(type = "Record<string, unknown>")]
    pub options: Map<String, Value>,
}

/// How an uploaded file reaches morphe-desktop.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum FileUse {
    /// Passed as the file.
    File,
    /// A .zip unpacked into a directory, passed as the directory.
    Folder,
}

/// The profile settings that decide which versions a patch is applied to.
#[derive(Debug, Clone, Copy, Default)]
pub struct VersionRules {
    /// Apply patches whatever versions they list (`--force`).
    pub force: bool,
    /// Count versions a patch lists as experimental.
    pub allow_experimental: bool,
}

#[derive(Debug, Default)]
pub struct Planned {
    pub enabled: Vec<PlannedPatch>,
    /// Selected, but not made for this version of the app.
    pub skipped: Vec<String>,
    /// Selected, but this version is only experimental for them and the
    /// profile doesn't allow that.
    pub skipped_experimental: Vec<String>,
    /// Selected and made for this version, but for other builds of it: the
    /// bundle pins version codes and the APK has none of them.
    pub wrong_build: Vec<String>,
    /// The version codes those patches want, by ABI (`ARM64_V8A` ...).
    pub wanted_codes: BTreeMap<String, i64>,
    /// Selected and applicable, but a required option has no value.
    pub missing_required: Vec<String>,
    /// Uploaded files the options use, by id.
    pub files: BTreeMap<i64, FileUse>,
}

/// Whether a patch applies to `version` of `package`.
#[derive(Debug, PartialEq, Eq)]
enum Fit {
    Yes,
    Experimental,
    No,
    /// Made for this version name, but pinned to other version codes, the
    /// codes morphe-desktop checks too (one version name can have several builds).
    WrongBuild(BTreeMap<String, i64>),
}

fn fit(p: &PatchInfo, package: &str, version: &str, version_code: Option<i64>) -> Fit {
    let Some(c) = p
        .compatible_packages
        .iter()
        .flatten()
        .find(|c| c.package_name.as_deref() == Some(package))
    else {
        return Fit::Yes;
    };
    let Some(targets) = &c.targets else { return Fit::Yes };
    // A target without a version means every version.
    match targets
        .iter()
        .find(|t| t.version.as_deref().is_none_or(|v| v == version))
    {
        None => Fit::No,
        Some(t) => match (&t.version_codes, version_code) {
            (Some(codes), Some(code)) if !codes.is_empty() && !codes.values().any(|c| *c == code) => {
                Fit::WrongBuild(codes.clone())
            }
            _ if t.is_experimental => Fit::Experimental,
            _ => Fit::Yes,
        },
    }
}

pub fn plan(
    sources: &[SourcePatches],
    package: &str,
    version: &str,
    version_code: Option<i64>,
    rules: VersionRules,
) -> Planned {
    let mut out = Planned::default();
    for s in sources {
        for p in s.patches.iter().filter(|p| p.selected) {
            if !rules.force {
                match fit(&p.info, package, version, version_code) {
                    Fit::Yes => {}
                    Fit::Experimental if rules.allow_experimental => {}
                    Fit::Experimental => {
                        out.skipped_experimental.push(p.info.name.clone());
                        continue;
                    }
                    Fit::No => {
                        out.skipped.push(p.info.name.clone());
                        continue;
                    }
                    Fit::WrongBuild(codes) => {
                        out.wrong_build.push(p.info.name.clone());
                        out.wanted_codes.extend(codes);
                        continue;
                    }
                }
            }
            let mut options = Map::new();
            for (decl, state) in p.info.options.iter().zip(&p.options) {
                let empty = state.value.is_null() || state.value.as_str().is_some_and(|s| s.trim().is_empty());
                if decl.required && empty && !out.missing_required.contains(&p.info.name) {
                    out.missing_required.push(p.info.name.clone());
                }
                let used = if decl.kind == Some(OptionKind::Folder) {
                    FileUse::Folder
                } else {
                    FileUse::File
                };
                for id in referenced_files(&state.value) {
                    out.files.insert(id, used);
                }
                options.insert(state.key.clone(), state.value.clone());
            }
            out.enabled.push(PlannedPatch {
                source_id: s.source_id,
                name: p.info.name.clone(),
                options,
            });
        }
    }
    out
}

/// Version codes the selected patches pin for `version` of the app, so a
/// build picks that build of the version when several are stored.
pub fn wanted_codes(sel: &ProfileSelection, version: Option<&str>) -> BTreeSet<i64> {
    let Some(version) = version else { return BTreeSet::new() };
    sel.sources
        .iter()
        .flat_map(|s| &s.resolved.patches)
        .filter(|p| p.selected)
        .flat_map(|p| p.info.compatible_packages.iter().flatten())
        .filter(|c| c.package_name.as_deref() == Some(sel.app.package_name.as_str()))
        .flat_map(|c| c.targets.iter().flatten())
        .filter(|t| t.version.as_deref().is_none_or(|v| v == version))
        .flat_map(|t| t.version_codes.iter().flat_map(|m| m.values().copied()))
        .collect()
}

/// morphe-desktop's options file: one entry covering all bundles of the
/// run, listing every patch so nothing falls back to its default. With a
/// single entry the CLI uses it whatever bundles are passed. Disabled
/// patches list their option defaults, or the CLI warns the file is out of date.
pub fn options_file(
    sources: &[SourcePatches],
    enabled: &[PlannedPatch],
    files: &HashMap<i64, PathBuf>,
) -> anyhow::Result<Value> {
    let mut patches = Map::new();
    for s in sources {
        for p in s.patches {
            // The CLI keys options by name alone. A single enabled entry
            // would also turn on a namesake the user explicitly disabled.
            if patches.contains_key(&p.info.name) && enabled.iter().any(|e| e.name == p.info.name) {
                anyhow::bail!(
                    "multiple bundles provide patch '{}'. Use only one of those sources in this profile",
                    p.info.name
                );
            }
            let defaults: Map<String, Value> = p
                .info
                .options
                .iter()
                .map(|o| (o.key.clone(), o.default.clone()))
                .collect();
            patches
                .entry(p.info.name.clone())
                .or_insert_with(|| json!({ "enabled": false, "options": defaults }));
        }
    }
    for p in enabled {
        let options: Map<String, Value> = p
            .options
            .iter()
            .map(|(k, v)| (k.clone(), localise(v.clone(), files)))
            .collect();
        patches.insert(p.name.clone(), json!({ "enabled": true, "options": options }));
    }
    Ok(json!([{ "meta": { "source": "supermorph" }, "patches": patches }]))
}

/// Replaces file markers with the local paths of the downloaded files.
fn localise(value: Value, files: &HashMap<i64, PathBuf>) -> Value {
    match value {
        Value::String(s) => match marker_id(&s).and_then(|id| files.get(&id)) {
            Some(path) => Value::String(path.to_string_lossy().into_owned()),
            None => Value::String(s),
        },
        Value::Array(items) => Value::Array(items.into_iter().map(|v| localise(v, files)).collect()),
        other => other,
    }
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::*;
    use crate::selection::rules::OptionState;

    fn patch(name: &str, selected: bool, versions: Option<&[&str]>, options: Value, values: Value) -> PatchState {
        let info: PatchInfo = serde_json::from_value(json!({
            "name": name, "description": null, "default": true, "category": null,
            "compatiblePackages": versions.map(|v| json!([{"packageName": "a.b", "name": null, "description": null,
                "apkFileType": null, "appIconColor": null, "formFactor": null, "signatures": null,
                // A trailing ! marks an experimental version.
                "targets": v.iter().map(|v| json!({"version": v.trim_end_matches('!'), "versionCodes": null,
                    "isExperimental": v.ends_with('!'), "minSdk": null, "description": null})).collect::<Vec<_>>()}])),
            "dependencies": [], "options": options
        }))
        .unwrap();
        let states = info
            .options
            .iter()
            .map(|o| OptionState {
                key: o.key.clone(),
                value: values[&o.key].clone(),
                changed: false,
                warning: None,
            })
            .collect();
        PatchState {
            info,
            selected,
            is_new: false,
            options: states,
        }
    }

    fn opt(key: &str, kind: Option<&str>, required: bool) -> Value {
        json!({"key": key, "title": null, "description": null, "required": required, "type": "String",
            "default": null, "values": null, "kind": kind})
    }

    #[test]
    fn skips_patches_for_other_versions_unless_forced() {
        let patches = [
            patch("Any", true, None, json!([]), json!({})),
            patch("V1", true, Some(&["1.0"]), json!([]), json!({})),
            patch("Off", false, Some(&["2.0"]), json!([]), json!({})),
        ];
        let sources = [SourcePatches {
            source_id: 1,
            patches: &patches,
        }];
        let p = plan(&sources, "a.b", "2.0", None, VersionRules::default());
        assert_eq!(p.enabled.iter().map(|p| p.name.as_str()).collect::<Vec<_>>(), ["Any"]);
        assert_eq!(p.skipped, ["V1"]);
        let forced = plan(
            &sources,
            "a.b",
            "2.0",
            None,
            VersionRules {
                force: true,
                ..Default::default()
            },
        );
        assert_eq!(forced.enabled.len(), 2);
    }

    #[test]
    fn checks_the_version_codes_a_bundle_pins() {
        // Facebook ships several builds as 589.0.0.103.55; the bundle wants two of them.
        let mut pinned = patch("Pinned", true, Some(&["589.0"]), json!([]), json!({}));
        let target = &mut pinned.info.compatible_packages.as_mut().unwrap()[0]
            .targets
            .as_mut()
            .unwrap()[0];
        target.version_codes = Some(
            [
                ("ARM64_V8A".to_string(), 707827137),
                ("ARMEABI_V7A".to_string(), 707827136),
            ]
            .into(),
        );
        let patches = [pinned, patch("Unpinned", true, Some(&["589.0"]), json!([]), json!({}))];
        let sources = [SourcePatches {
            source_id: 1,
            patches: &patches,
        }];

        let other = plan(&sources, "a.b", "589.0", Some(708024872), VersionRules::default());
        assert_eq!(other.wrong_build, ["Pinned"]);
        assert_eq!(other.wanted_codes["ARM64_V8A"], 707827137);
        assert_eq!(
            other.enabled.iter().map(|p| p.name.as_str()).collect::<Vec<_>>(),
            ["Unpinned"]
        );

        let right = plan(&sources, "a.b", "589.0", Some(707827137), VersionRules::default());
        assert!(right.wrong_build.is_empty());
        assert_eq!(right.enabled.len(), 2);
        // An APK whose code isn't known isn't turned away.
        assert_eq!(
            plan(&sources, "a.b", "589.0", None, VersionRules::default())
                .enabled
                .len(),
            2
        );
        let forced = VersionRules {
            force: true,
            ..Default::default()
        };
        assert_eq!(plan(&sources, "a.b", "589.0", Some(708024872), forced).enabled.len(), 2);
    }

    #[test]
    fn experimental_versions_need_the_profile_setting() {
        let patches = [patch("Exp", true, Some(&["1.0", "2.0!"]), json!([]), json!({}))];
        let sources = [SourcePatches {
            source_id: 1,
            patches: &patches,
        }];
        let p = plan(&sources, "a.b", "2.0", None, VersionRules::default());
        assert!(p.enabled.is_empty());
        assert_eq!(p.skipped_experimental, ["Exp"]);
        let allowed = VersionRules {
            allow_experimental: true,
            ..Default::default()
        };
        assert_eq!(plan(&sources, "a.b", "2.0", None, allowed).enabled.len(), 1);
        assert_eq!(
            plan(&sources, "a.b", "1.0", None, VersionRules::default())
                .enabled
                .len(),
            1
        );
    }

    #[test]
    fn finds_required_options_and_files() {
        let patches = [
            patch(
                "Needs name",
                true,
                None,
                json!([opt("name", None, true)]),
                json!({"name": null}),
            ),
            patch(
                "Icon",
                true,
                None,
                json!([opt("icon", Some("Folder"), false)]),
                json!({"icon": "sm-file:4"}),
            ),
        ];
        let sources = [SourcePatches {
            source_id: 1,
            patches: &patches,
        }];
        let p = plan(&sources, "a.b", "1.0", None, VersionRules::default());
        assert_eq!(p.missing_required, ["Needs name"]);
        assert_eq!(p.files, BTreeMap::from([(4, FileUse::Folder)]));
    }

    #[test]
    fn writes_the_options_file() {
        let patches = [
            patch(
                "On",
                true,
                None,
                json!([opt("icon", Some("Image"), false)]),
                json!({"icon": "sm-file:4"}),
            ),
            patch("Off", false, None, json!([opt("x", None, false)]), json!({"x": "y"})),
        ];
        let sources = [SourcePatches {
            source_id: 1,
            patches: &patches,
        }];
        let p = plan(&sources, "a.b", "1.0", None, VersionRules::default());
        let files = HashMap::from([(4, PathBuf::from("/work/files/4-icon.png"))]);
        let file = options_file(&sources, &p.enabled, &files).unwrap();
        let root = &file[0]["patches"];
        assert_eq!(
            root["On"],
            json!({"enabled": true, "options": {"icon": "/work/files/4-icon.png"}})
        );
        assert_eq!(root["Off"], json!({"enabled": false, "options": {"x": null}}));
        assert_eq!(file.as_array().unwrap().len(), 1);
    }
}
