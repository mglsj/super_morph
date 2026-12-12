//! Patch selection semantics, mirroring the Morphe Android manager.
//!
//! A profile stores, per patch source, the full list of selected patches and
//! a snapshot of every patch the bundle offered when it was saved ("seen").
//! On read:
//! - nothing saved yet: patches that are on by default are selected;
//! - saved: the saved selection, plus patches that are new since the
//!   snapshot and on by default;
//! - selected patches the bundle no longer has are reported as removed.
//!
//! Option values are stored only when they differ from the default. On read
//! each stored value is checked against the current option declaration; a
//! value that no longer fits is ignored (the default applies) with a warning.

use std::collections::{HashMap, HashSet};

use serde::Serialize;
use serde_json::Value;
use ts_rs::TS;

use crate::metadata::{OptionKind, PatchInfo, PatchOption};

/// Option values that point at an uploaded file look like `sm-file:<id>`.
const FILE_MARKER: &str = "sm-file:";

/// The option value that refers to uploaded file `id`.
pub fn file_marker(id: i64) -> String {
    format!("{FILE_MARKER}{id}")
}

/// The uploaded file a string value refers to, if it is a marker.
pub fn marker_id(s: &str) -> Option<i64> {
    s.strip_prefix(FILE_MARKER)?.parse().ok()
}

/// File ids referenced by a value (a marker or a list of markers).
pub fn referenced_files(value: &Value) -> Vec<i64> {
    match value {
        Value::String(s) => marker_id(s).into_iter().collect(),
        Value::Array(items) => items.iter().flat_map(referenced_files).collect(),
        _ => vec![],
    }
}

/// Whether an uploaded file's name has one of the option's allowed extensions.
pub fn allows_file_name(opt: &PatchOption, name: &str) -> bool {
    let name = name.to_ascii_lowercase();
    match opt.allowed_extensions.as_deref() {
        None | Some([]) => true,
        Some(exts) => exts
            .iter()
            .any(|e| name.ends_with(&format!(".{}", e.trim_start_matches('.').to_ascii_lowercase()))),
    }
}

/// Rewrites file markers using `remap` (old id -> new id), e.g. when a profile is copied.
pub fn remap_markers(value: Value, remap: &HashMap<i64, i64>) -> Value {
    match value {
        Value::String(s) => match marker_id(&s).and_then(|id| remap.get(&id)) {
            Some(new) => Value::String(file_marker(*new)),
            None => Value::String(s),
        },
        Value::Array(items) => Value::Array(items.into_iter().map(|v| remap_markers(v, remap)).collect()),
        other => other,
    }
}

/// What a profile has stored for one source.
#[derive(Debug, Default, Clone)]
pub struct Saved {
    pub selected: HashSet<String>,
    pub seen: HashSet<String>,
}

impl Saved {
    /// A selection counts as saved once a snapshot exists.
    pub fn is_saved(&self) -> bool {
        !self.seen.is_empty()
    }
}

/// Stored option values: patch name -> option key -> value.
pub type StoredOptions = HashMap<String, HashMap<String, Value>>;

#[derive(Debug, Clone, Serialize, TS)]
#[ts(export)]
pub struct PatchState {
    pub info: PatchInfo,
    pub selected: bool,
    /// Added to the bundle since the selection was last saved.
    pub is_new: bool,
    pub options: Vec<OptionState>,
}

#[derive(Debug, Clone, Serialize, TS)]
#[ts(export)]
pub struct OptionState {
    pub key: String,
    /// The value that will be used: the stored one, or the default.
    pub value: Value,
    /// Differs from the option's default.
    pub changed: bool,
    /// Why a stored value was ignored.
    pub warning: Option<String>,
}

#[derive(Debug, Clone, Default, Serialize, TS)]
#[ts(export)]
pub struct Resolved {
    pub patches: Vec<PatchState>,
    /// Selected patches the bundle no longer has.
    pub removed: Vec<String>,
}

/// Applies the stored selection and options to the patches currently
/// offered for the app.
pub fn resolve(applicable: Vec<PatchInfo>, saved: &Saved, stored: &StoredOptions) -> Resolved {
    let names: HashSet<&str> = applicable.iter().map(|p| p.name.as_str()).collect();
    let mut removed: Vec<String> = saved
        .selected
        .iter()
        .filter(|n| !names.contains(n.as_str()))
        .cloned()
        .collect();
    removed.sort();

    let patches = applicable
        .into_iter()
        .map(|info| {
            let is_new = saved.is_saved() && !saved.seen.contains(&info.name);
            let selected = if saved.is_saved() && !is_new {
                saved.selected.contains(&info.name)
            } else {
                info.default
            };
            let patch_stored = stored.get(&info.name);
            let options = info
                .options
                .iter()
                .map(|opt| resolve_option(opt, patch_stored.and_then(|m| m.get(&opt.key))))
                .collect();
            PatchState {
                info,
                selected,
                is_new,
                options,
            }
        })
        .collect();
    Resolved { patches, removed }
}

fn resolve_option(opt: &PatchOption, stored: Option<&Value>) -> OptionState {
    let (value, warning) = match stored {
        None => (opt.default.clone(), None),
        Some(v) => match validate_value(opt, v) {
            Ok(()) => (v.clone(), None),
            Err(e) => (
                opt.default.clone(),
                Some(format!("saved value was reset to the default: {e}")),
            ),
        },
    };
    OptionState {
        key: opt.key.clone(),
        changed: value != opt.default,
        value,
        warning,
    }
}

/// Checks a value against an option's declared type and bounds. The
/// patch's own validator only runs at build time.
pub fn validate_value(opt: &PatchOption, value: &Value) -> Result<(), String> {
    // The default and the patch's own presets are always acceptable.
    if *value == opt.default || opt.values.iter().flatten().any(|p| p.value == *value) {
        return Ok(());
    }
    // Morphe options hold `T?`: null means "not set", allowed unless required.
    if value.is_null() {
        return if opt.required {
            Err("a value is required".into())
        } else {
            Ok(())
        };
    }
    let base = opt.option_type.strip_suffix('?').unwrap_or(&opt.option_type);

    if let Some(kind) = opt.kind.filter(|k| k.is_file()) {
        let is_marker = |v: &Value| v.as_str().and_then(marker_id).is_some();
        let ok = match value {
            Value::Array(items) => kind == OptionKind::Files && items.iter().all(is_marker),
            v => is_marker(v),
        };
        return if ok { Ok(()) } else { Err("upload a file".into()) };
    }

    check_type(base, value)?;
    let in_bounds = |n: f64| opt.min.is_none_or(|min| n >= min) && opt.max.is_none_or(|max| n <= max);
    match opt.kind {
        Some(OptionKind::IntSlider | OptionKind::FloatSlider) => {
            let n = value.as_f64().ok_or("expected a number")?;
            if !in_bounds(n) {
                return Err(format!("must be between {} and {}", fmt_num(opt.min), fmt_num(opt.max)));
            }
        }
        Some(OptionKind::IntRange | OptionKind::FloatRange) => {
            let pair: Vec<f64> = value
                .as_array()
                .into_iter()
                .flatten()
                .filter_map(Value::as_f64)
                .collect();
            if pair.len() != 2 || pair[0] > pair[1] || !pair.iter().all(|n| in_bounds(*n)) {
                return Err(format!(
                    "expected a range [low, high] within {}-{}",
                    fmt_num(opt.min),
                    fmt_num(opt.max)
                ));
            }
        }
        // #RRGGBB / #AARRGGBB, or a resource such as @android:color/black.
        Some(OptionKind::Color) => {
            let s = value.as_str().unwrap_or_default();
            let valid = match s.strip_prefix('#') {
                Some(hex) => matches!(hex.len(), 6 | 8) && hex.chars().all(|c| c.is_ascii_hexdigit()),
                None => s.len() > 1 && s.starts_with('@'),
            };
            if !valid {
                return Err("expected a colour like #RRGGBB or a resource like @android:color/black".into());
            }
        }
        _ => {}
    }
    Ok(())
}

fn fmt_num(n: Option<f64>) -> String {
    n.map(|n| n.to_string()).unwrap_or_else(|| "?".into())
}

/// Checks a JSON value against a Kotlin-style type name.
fn check_type(ty: &str, value: &Value) -> Result<(), String> {
    let ty = ty.trim();
    if let Some(inner) = ty
        .strip_prefix("List<")
        .or_else(|| ty.strip_prefix("Set<"))
        .and_then(|t| t.strip_suffix('>'))
    {
        let items = value.as_array().ok_or("expected a list")?;
        let inner = inner.strip_suffix('?').unwrap_or(inner);
        return items.iter().try_for_each(|v| check_type(inner, v));
    }
    let ok = match ty {
        "Boolean" => value.is_boolean(),
        "Int" => value.as_i64().is_some_and(|n| i32::try_from(n).is_ok()),
        "Long" => value.is_i64() || value.is_u64(),
        "Float" | "Double" => value.is_number(),
        "String" => value.is_string(),
        // Unknown types are left to the patcher.
        _ => true,
    };
    if ok {
        Ok(())
    } else {
        Err(format!("expected {}", describe(ty)))
    }
}

fn describe(ty: &str) -> &'static str {
    match ty {
        "Boolean" => "true or false",
        "Int" | "Long" => "a whole number",
        "Float" | "Double" => "a number",
        "String" => "text",
        _ => "a different value",
    }
}

/// Values worth storing: only those that differ from the default.
pub fn changed_values(patch: &PatchInfo, submitted: &HashMap<String, Value>) -> Result<HashMap<String, Value>, String> {
    let mut out = HashMap::new();
    for (key, value) in submitted {
        let opt = patch
            .options
            .iter()
            .find(|o| &o.key == key)
            .ok_or_else(|| format!("unknown option {key}"))?;
        if *value == opt.default {
            continue;
        }
        validate_value(opt, value).map_err(|e| format!("{}: {e}", opt.title.as_deref().unwrap_or(key)))?;
        out.insert(key.clone(), value.clone());
    }
    Ok(out)
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::*;

    fn opt(key: &str, ty: &str, default: Value) -> PatchOption {
        PatchOption {
            key: key.into(),
            title: None,
            description: None,
            required: false,
            option_type: ty.into(),
            default,
            values: None,
            kind: None,
            min: None,
            max: None,
            step: None,
            allowed_extensions: None,
            recommended_size: None,
        }
    }

    fn patch(name: &str, default: bool, options: Vec<PatchOption>) -> PatchInfo {
        PatchInfo {
            name: name.into(),
            description: None,
            default,
            category: None,
            compatible_packages: None,
            dependencies: vec![],
            options,
        }
    }

    fn set(names: &[&str]) -> HashSet<String> {
        names.iter().map(|s| s.to_string()).collect()
    }

    fn selected(r: &Resolved) -> Vec<&str> {
        r.patches
            .iter()
            .filter(|p| p.selected)
            .map(|p| p.info.name.as_str())
            .collect()
    }

    #[test]
    fn nothing_saved_uses_defaults() {
        let r = resolve(
            vec![patch("a", true, vec![]), patch("b", false, vec![])],
            &Saved::default(),
            &HashMap::new(),
        );
        assert_eq!(selected(&r), ["a"]);
        assert!(r.patches.iter().all(|p| !p.is_new));
    }

    #[test]
    fn saved_selection_wins_over_defaults() {
        let saved = Saved {
            selected: set(&["b"]),
            seen: set(&["a", "b"]),
        };
        let r = resolve(
            vec![patch("a", true, vec![]), patch("b", false, vec![])],
            &saved,
            &HashMap::new(),
        );
        assert_eq!(selected(&r), ["b"]);
    }

    #[test]
    fn new_patches_get_their_default_and_are_flagged() {
        let saved = Saved {
            selected: set(&["a"]),
            seen: set(&["a", "off"]),
        };
        let r = resolve(
            vec![
                patch("a", true, vec![]),
                patch("off", true, vec![]),
                patch("new-on", true, vec![]),
                patch("new-off", false, vec![]),
            ],
            &saved,
            &HashMap::new(),
        );
        // "off" was seen and deselected, so it stays off even though it defaults on.
        assert_eq!(selected(&r), ["a", "new-on"]);
        let new: Vec<_> = r
            .patches
            .iter()
            .filter(|p| p.is_new)
            .map(|p| p.info.name.as_str())
            .collect();
        assert_eq!(new, ["new-on", "new-off"]);
    }

    #[test]
    fn removed_patches_are_reported() {
        let saved = Saved {
            selected: set(&["a", "gone", "also-gone"]),
            seen: set(&["a", "gone", "also-gone"]),
        };
        let r = resolve(vec![patch("a", true, vec![])], &saved, &HashMap::new());
        assert_eq!(r.removed, ["also-gone", "gone"]);
    }

    #[test]
    fn stored_options_apply_and_invalid_ones_fall_back() {
        let p = patch(
            "p",
            true,
            vec![
                opt("name", "String", json!("x")),
                opt("count", "Int", json!(1)),
                opt("flag", "Boolean", json!(false)),
            ],
        );
        let stored: StoredOptions = HashMap::from([(
            "p".into(),
            HashMap::from([
                ("name".into(), json!("custom")),
                ("count".into(), json!("not a number")),
                ("unknown".into(), json!(5)),
            ]),
        )]);
        let r = resolve(vec![p], &Saved::default(), &stored);
        let o = &r.patches[0].options;
        assert_eq!(
            (o[0].value.clone(), o[0].changed, o[0].warning.is_none()),
            (json!("custom"), true, true)
        );
        assert_eq!((o[1].value.clone(), o[1].changed), (json!(1), false));
        assert!(o[1].warning.as_deref().unwrap().contains("whole number"));
        assert_eq!((o[2].value.clone(), o[2].changed), (json!(false), false));
    }

    #[test]
    fn validates_types() {
        assert!(validate_value(&opt("k", "Boolean", json!(false)), &json!(true)).is_ok());
        assert!(validate_value(&opt("k", "Boolean", json!(false)), &json!("true")).is_err());
        assert!(validate_value(&opt("k", "Int", json!(0)), &json!(5)).is_ok());
        assert!(validate_value(&opt("k", "Int", json!(0)), &json!(5.5)).is_err());
        assert!(validate_value(&opt("k", "Int", json!(0)), &json!(3_000_000_000_i64)).is_err());
        assert!(validate_value(&opt("k", "Long", json!(0)), &json!(3_000_000_000_i64)).is_ok());
        assert!(validate_value(&opt("k", "Float", json!(0.0)), &json!(2)).is_ok());
        assert!(validate_value(&opt("k", "List<String>", json!([])), &json!(["a", "b"])).is_ok());
        assert!(validate_value(&opt("k", "List<String>", json!([])), &json!(["a", 1])).is_err());
        assert!(validate_value(&opt("k", "Mystery", json!(0)), &json!({"any": 1})).is_ok());
    }

    #[test]
    fn null_means_unset_unless_required() {
        assert!(validate_value(&opt("k", "String?", json!("x")), &Value::Null).is_ok());
        // Real bundles declare `String` options with null defaults: Morphe values are `T?`.
        assert!(validate_value(&opt("k", "String", json!("x")), &Value::Null).is_ok());
        let mut required = opt("k", "String?", json!("x"));
        required.required = true;
        assert!(validate_value(&required, &Value::Null).is_err());
        // The default is always acceptable, even a null one on a required option.
        let mut required_null = opt("k", "String?", Value::Null);
        required_null.required = true;
        assert!(validate_value(&required_null, &Value::Null).is_ok());
    }

    #[test]
    fn validates_kinds() {
        let mut slider = opt("k", "Int", json!(5));
        slider.kind = Some(OptionKind::IntSlider);
        (slider.min, slider.max) = (Some(0.0), Some(10.0));
        assert!(validate_value(&slider, &json!(10)).is_ok());
        assert!(validate_value(&slider, &json!(11)).is_err());

        let mut range = opt("k", "List<Int>", json!([1, 2]));
        range.kind = Some(OptionKind::IntRange);
        (range.min, range.max) = (Some(0.0), Some(10.0));
        assert!(validate_value(&range, &json!([3, 4])).is_ok());
        assert!(validate_value(&range, &json!([4, 3])).is_err());
        assert!(validate_value(&range, &json!([3])).is_err());

        let mut color = opt("k", "String", json!("#000000"));
        color.kind = Some(OptionKind::Color);
        assert!(validate_value(&color, &json!("#FFAA00")).is_ok());
        assert!(validate_value(&color, &json!("#FFAA00CC")).is_ok());
        assert!(validate_value(&color, &json!("@android:color/black")).is_ok());
        assert!(validate_value(&color, &json!("red")).is_err());
        assert!(validate_value(&color, &json!("#12345")).is_err());

        // Presets are valid even when they don't look like the kind (YouTube's "in-app" theme).
        let mut theme = opt("k", "String", json!("#000000"));
        theme.kind = Some(OptionKind::Color);
        theme.values = Some(vec![crate::metadata::OptionPreset {
            label: "In app".into(),
            value: json!("in-app"),
        }]);
        assert!(validate_value(&theme, &json!("in-app")).is_ok());

        let mut file = opt("k", "String?", Value::Null);
        file.kind = Some(OptionKind::Image);
        assert!(validate_value(&file, &json!("sm-file:3")).is_ok());
        assert!(validate_value(&file, &json!("/etc/passwd")).is_err());
        let mut files = opt("k", "List<String>", json!([]));
        files.kind = Some(OptionKind::Files);
        assert!(validate_value(&files, &json!(["sm-file:1", "sm-file:2"])).is_ok());
        assert!(validate_value(&files, &json!(["sm-file:1", "x"])).is_err());
    }

    #[test]
    fn file_extensions() {
        let mut o = opt("k", "String?", Value::Null);
        assert!(allows_file_name(&o, "anything.bin"));
        o.allowed_extensions = Some(vec!["png".into(), ".JPG".into()]);
        assert!(allows_file_name(&o, "Icon.PNG"));
        assert!(allows_file_name(&o, "a.jpg"));
        assert!(!allows_file_name(&o, "a.gif"));
        assert!(!allows_file_name(&o, "png"));
    }

    #[test]
    fn file_markers() {
        assert_eq!(file_marker(3), "sm-file:3");
        assert_eq!(marker_id("sm-file:3"), Some(3));
        assert_eq!(marker_id("sm-file:x"), None);
        assert_eq!(referenced_files(&json!(["sm-file:1", "x", "sm-file:2"])), [1, 2]);
        let remap = HashMap::from([(1, 10), (2, 20)]);
        assert_eq!(remap_markers(json!("sm-file:1"), &remap), json!("sm-file:10"));
        assert_eq!(
            remap_markers(json!(["sm-file:2", "sm-file:3"]), &remap),
            json!(["sm-file:20", "sm-file:3"])
        );
        assert_eq!(remap_markers(json!("sm-file:12"), &remap), json!("sm-file:12"));
        assert_eq!(remap_markers(json!(5), &remap), json!(5));
    }

    #[test]
    fn only_changed_values_are_stored() {
        let p = patch(
            "p",
            true,
            vec![opt("a", "String", json!("x")), opt("b", "Int", json!(1))],
        );
        let submitted = HashMap::from([("a".into(), json!("x")), ("b".into(), json!(2))]);
        assert_eq!(
            changed_values(&p, &submitted).unwrap(),
            HashMap::from([("b".to_string(), json!(2))])
        );
        assert!(changed_values(&p, &HashMap::from([("b".into(), json!("no"))])).is_err());
        assert!(changed_values(&p, &HashMap::from([("zzz".into(), json!(1))])).is_err());
    }
}
