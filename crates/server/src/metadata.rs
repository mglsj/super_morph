//! Patch bundle metadata, as printed by the helper (`helper/`), plus the
//! per-app summaries the UI needs.

use std::{cmp::Ordering, collections::BTreeMap};

use serde::{Deserialize, Serialize};
use ts_rs::TS;

/// Helper JSON schema this server understands.
pub const HELPER_SCHEMA: u32 = 2;

#[derive(Debug, Clone, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export)]
pub struct BundleMetadata {
    pub schema: u32,
    pub signer: Option<String>,
    pub signature_error: Option<String>,
    pub manifest: Option<BundleManifest>,
    pub patches: Vec<PatchInfo>,
}

#[derive(Debug, Clone, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export)]
pub struct BundleManifest {
    pub name: Option<String>,
    pub version: Option<String>,
    pub description: Option<String>,
    pub source: Option<String>,
    pub author: Option<String>,
    pub website: Option<String>,
    pub license: Option<String>,
    pub patcher_version: Option<String>,
    pub requires_newer_patcher: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export)]
pub struct PatchInfo {
    pub name: String,
    pub description: Option<String>,
    /// Enabled unless the user turns it off.
    pub default: bool,
    pub category: Option<String>,
    /// `None` for universal patches (any app).
    pub compatible_packages: Option<Vec<CompatiblePackage>>,
    pub dependencies: Vec<String>,
    pub options: Vec<PatchOption>,
}

#[derive(Debug, Clone, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export)]
pub struct CompatiblePackage {
    pub package_name: Option<String>,
    pub name: Option<String>,
    pub description: Option<String>,
    pub apk_file_type: Option<String>,
    /// `#RRGGBB`
    pub app_icon_color: Option<String>,
    pub form_factor: Option<String>,
    /// SHA-256 digests of the app signing certificates the patches expect.
    #[serde(default)]
    pub signatures: Option<Vec<String>>,
    /// `None` means any version.
    pub targets: Option<Vec<AppTarget>>,
}

#[derive(Debug, Clone, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export)]
pub struct AppTarget {
    pub version: Option<String>,
    /// Version code per ABI (`ARM64_V8A` ...), when the bundle pins them.
    #[serde(default)]
    pub version_codes: Option<std::collections::BTreeMap<String, i64>>,
    pub is_experimental: bool,
    pub min_sdk: Option<i32>,
    pub description: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export)]
pub struct PatchOption {
    pub key: String,
    pub title: Option<String>,
    pub description: Option<String>,
    pub required: bool,
    /// Kotlin-style type: `Boolean`, `Int`, `String`, `List<String>`, with `?` if nullable.
    #[serde(rename = "type")]
    pub option_type: String,
    pub default: serde_json::Value,
    /// Preset choices.
    pub values: Option<Vec<OptionPreset>>,
    /// Widget hint; `None` for a plain field.
    pub kind: Option<OptionKind>,
    #[serde(default)]
    pub min: Option<f64>,
    #[serde(default)]
    pub max: Option<f64>,
    #[serde(default)]
    pub step: Option<f64>,
    #[serde(default)]
    pub allowed_extensions: Option<Vec<String>>,
    #[serde(default)]
    pub recommended_size: Option<ImageSize>,
}

/// The Morphe option subclass, which says how the value is edited.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, TS)]
#[ts(export)]
pub enum OptionKind {
    Image,
    FilePath,
    Files,
    Folder,
    Color,
    IntSlider,
    FloatSlider,
    IntRange,
    FloatRange,
    /// A kind from a newer Morphe that this server doesn't know; edited as a plain field.
    Other,
}

impl<'de> Deserialize<'de> for OptionKind {
    fn deserialize<D: serde::Deserializer<'de>>(d: D) -> Result<Self, D::Error> {
        Ok(match String::deserialize(d)?.as_str() {
            "Image" => Self::Image,
            "FilePath" => Self::FilePath,
            "Files" => Self::Files,
            "Folder" => Self::Folder,
            "Color" => Self::Color,
            "IntSlider" => Self::IntSlider,
            "FloatSlider" => Self::FloatSlider,
            "IntRange" => Self::IntRange,
            "FloatRange" => Self::FloatRange,
            _ => Self::Other,
        })
    }
}

impl OptionKind {
    /// Whether the value is an uploaded file (or a list of them).
    pub fn is_file(self) -> bool {
        matches!(self, Self::Image | Self::FilePath | Self::Files | Self::Folder)
    }
}

#[derive(Debug, Clone, Serialize, Deserialize, TS)]
#[ts(export)]
pub struct OptionPreset {
    pub label: String,
    pub value: serde_json::Value,
}

#[derive(Debug, Clone, Serialize, Deserialize, TS)]
#[ts(export)]
pub struct ImageSize {
    pub width: u32,
    pub height: u32,
}

impl PatchInfo {
    pub fn is_universal(&self) -> bool {
        self.compatible_packages.is_none()
    }

    /// Universal patches apply to every package.
    pub fn applies_to(&self, package: &str) -> bool {
        match &self.compatible_packages {
            None => true,
            Some(pkgs) => pkgs.iter().any(|p| p.package_name.as_deref() == Some(package)),
        }
    }
}

/// Compares dotted version strings numerically where possible
/// (`21.47.483 > 21.5.1`), falling back to text for non-numeric parts.
pub fn compare_versions(a: &str, b: &str) -> Ordering {
    let mut ia = a.split(['.', '-', '+']);
    let mut ib = b.split(['.', '-', '+']);
    loop {
        match (ia.next(), ib.next()) {
            (None, None) => return Ordering::Equal,
            (Some(_), None) => return Ordering::Greater,
            (None, Some(_)) => return Ordering::Less,
            (Some(x), Some(y)) => {
                let ord = match (x.parse::<u64>(), y.parse::<u64>()) {
                    (Ok(x), Ok(y)) => x.cmp(&y),
                    _ => x.cmp(y),
                };
                if ord != Ordering::Equal {
                    return ord;
                }
            }
        }
    }
}

#[derive(Debug, Clone, Serialize, TS)]
#[ts(export)]
pub struct PackageSummary {
    pub package_name: String,
    pub name: Option<String>,
    pub icon_color: Option<String>,
    /// Patches made for this app (universal ones not counted).
    pub patch_count: usize,
    /// Every version some patch targets, newest first.
    pub versions: Vec<VersionSummary>,
    /// The version the most patches support, ignoring experimental ones;
    /// newest wins a tie. `None` if no patch names a version.
    pub recommended_version: Option<String>,
}

#[derive(Debug, Clone, Serialize, TS)]
#[ts(export)]
pub struct VersionSummary {
    pub version: String,
    /// Experimental for every patch that names it.
    pub experimental: bool,
    pub patch_count: usize,
}

/// One summary per app the bundle has patches for, sorted by name.
pub fn package_summaries(patches: &[PatchInfo]) -> Vec<PackageSummary> {
    struct Acc {
        name: Option<String>,
        color: Option<String>,
        patch_count: usize,
        // version -> (patch count, any non-experimental mention)
        versions: BTreeMap<String, (usize, bool)>,
    }
    let mut by_pkg: BTreeMap<String, Acc> = BTreeMap::new();
    for patch in patches {
        for pkg in patch.compatible_packages.iter().flatten() {
            let Some(pkg_name) = &pkg.package_name else { continue };
            let acc = by_pkg.entry(pkg_name.clone()).or_insert_with(|| Acc {
                name: None,
                color: None,
                patch_count: 0,
                versions: BTreeMap::new(),
            });
            acc.patch_count += 1;
            acc.name = acc.name.take().or_else(|| pkg.name.clone());
            acc.color = acc.color.take().or_else(|| pkg.app_icon_color.clone());
            for target in pkg.targets.iter().flatten() {
                let Some(version) = &target.version else { continue };
                let entry = acc.versions.entry(version.clone()).or_insert((0, false));
                entry.0 += 1;
                entry.1 |= !target.is_experimental;
            }
        }
    }

    let mut out: Vec<PackageSummary> = by_pkg
        .into_iter()
        .map(|(package_name, acc)| {
            let mut versions: Vec<VersionSummary> = acc
                .versions
                .into_iter()
                .map(|(version, (patch_count, stable))| VersionSummary {
                    version,
                    experimental: !stable,
                    patch_count,
                })
                .collect();
            versions.sort_by(|a, b| compare_versions(&b.version, &a.version));
            let recommended_version = versions
                .iter()
                .filter(|v| !v.experimental)
                // max_by keeps the last maximum; versions are newest first,
                // so reverse to make the newest win ties.
                .rev()
                .max_by_key(|v| v.patch_count)
                .map(|v| v.version.clone());
            PackageSummary {
                package_name,
                name: acc.name,
                icon_color: acc.color,
                patch_count: acc.patch_count,
                versions,
                recommended_version,
            }
        })
        .collect();
    out.sort_by(|a, b| {
        let key = |p: &PackageSummary| p.name.clone().unwrap_or_else(|| p.package_name.clone()).to_lowercase();
        key(a).cmp(&key(b))
    });
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    fn target(v: &str, experimental: bool) -> AppTarget {
        AppTarget {
            version: Some(v.into()),
            version_codes: None,
            is_experimental: experimental,
            min_sdk: None,
            description: None,
        }
    }

    fn patch(name: &str, pkgs: Option<Vec<(&str, Vec<AppTarget>)>>) -> PatchInfo {
        PatchInfo {
            name: name.into(),
            description: None,
            default: true,
            category: None,
            compatible_packages: pkgs.map(|ps| {
                ps.into_iter()
                    .map(|(pkg, targets)| CompatiblePackage {
                        package_name: Some(pkg.into()),
                        name: Some(pkg.to_uppercase()),
                        description: None,
                        apk_file_type: None,
                        app_icon_color: Some("#FF0000".into()),
                        form_factor: None,
                        signatures: None,
                        targets: Some(targets),
                    })
                    .collect()
            }),
            dependencies: vec![],
            options: vec![],
        }
    }

    #[test]
    fn compares_versions_numerically() {
        assert_eq!(compare_versions("21.47.483", "21.5.1"), Ordering::Greater);
        assert_eq!(compare_versions("1.2", "1.2.0"), Ordering::Less);
        assert_eq!(compare_versions("2.0.0", "2.0.0"), Ordering::Equal);
        assert_eq!(compare_versions("2.0.0-beta", "2.0.0-alpha"), Ordering::Greater);
    }

    #[test]
    fn universal_patches_apply_everywhere() {
        let u = patch("u", None);
        let y = patch("y", Some(vec![("yt", vec![])]));
        assert!(u.is_universal() && u.applies_to("anything"));
        assert!(y.applies_to("yt") && !y.applies_to("reddit"));
    }

    #[test]
    fn summarises_packages_and_recommends_most_supported_stable_version() {
        let patches = vec![
            patch(
                "a",
                Some(vec![(
                    "yt",
                    vec![target("20.1", false), target("20.2", false), target("21.0", true)],
                )]),
            ),
            patch(
                "b",
                Some(vec![("yt", vec![target("20.1", false), target("20.2", false)])]),
            ),
            patch(
                "c",
                Some(vec![
                    ("yt", vec![target("20.1", false)]),
                    ("music", vec![target("7.0", false)]),
                ]),
            ),
            patch("u", None),
        ];
        let sums = package_summaries(&patches);
        assert_eq!(
            sums.iter().map(|s| s.package_name.as_str()).collect::<Vec<_>>(),
            ["music", "yt"]
        );

        let yt = &sums[1];
        assert_eq!(yt.patch_count, 3);
        assert_eq!(yt.icon_color.as_deref(), Some("#FF0000"));
        let versions: Vec<_> = yt
            .versions
            .iter()
            .map(|v| (v.version.as_str(), v.experimental, v.patch_count))
            .collect();
        assert_eq!(versions, [("21.0", true, 1), ("20.2", false, 2), ("20.1", false, 3)]);
        // 20.1 is supported by all three patches; experimental 21.0 is skipped.
        assert_eq!(yt.recommended_version.as_deref(), Some("20.1"));
    }

    #[test]
    fn newest_version_wins_a_tie() {
        let patches = vec![patch(
            "a",
            Some(vec![("yt", vec![target("1.0", false), target("1.1", false)])]),
        )];
        assert_eq!(
            package_summaries(&patches)[0].recommended_version.as_deref(),
            Some("1.1")
        );
    }

    #[test]
    fn no_recommendation_when_only_experimental() {
        let patches = vec![patch("a", Some(vec![("yt", vec![target("1.0", true)])]))];
        assert_eq!(package_summaries(&patches)[0].recommended_version, None);
    }

    #[test]
    fn parses_helper_output() {
        let json = r##"{"schema":2,"signer":"abc=","signatureError":null,
          "manifest":{"name":"Morphe Patches","version":"2.5.0","description":null,"source":null,"author":null,
            "website":null,"license":null,"patcherVersion":"2.8.2","requiresNewerPatcher":false},
          "patches":[{"name":"Change installer source","description":"Spoofs.","default":false,"category":null,
            "compatiblePackages":null,"dependencies":[],
            "options":[{"key":"packageInstallerName","title":"Name","description":null,"required":false,
              "type":"String","default":"com.android.vending",
              "values":[{"label":"Google Play","value":"com.android.vending"}],"kind":null}]},
            {"name":"Theme","description":null,"default":true,"category":null,
             "compatiblePackages":[{"packageName":"com.google.android.youtube","name":"YouTube","description":null,
               "apkFileType":"APK_REQUIRED","appIconColor":"#FF0033","formFactor":"MOBILE",
               "targets":[{"version":"20.1","isExperimental":false,"minSdk":26,"description":null}]}],
             "dependencies":["Settings"],
             "options":[{"key":"accent","title":"Accent","description":null,"required":true,"type":"String?",
               "default":null,"values":null,"kind":"IntSlider","min":0,"max":10,"step":1},
              {"key":"future","title":null,"description":null,"required":false,"type":"String",
               "default":null,"values":null,"kind":"Hologram"}]}]}"##;
        let m: BundleMetadata = serde_json::from_str(json).unwrap();
        assert_eq!(m.schema, HELPER_SCHEMA);
        assert_eq!(m.patches.len(), 2);
        assert!(m.patches[0].is_universal());
        assert_eq!(m.patches[1].options[0].max, Some(10.0));
        assert_eq!(m.patches[1].options[0].kind, Some(OptionKind::IntSlider));
        // A kind from a newer Morphe is read as a plain field.
        assert_eq!(m.patches[1].options[1].kind, Some(OptionKind::Other));
        assert_eq!(m.manifest.unwrap().version.as_deref(), Some("2.5.0"));
    }
}
