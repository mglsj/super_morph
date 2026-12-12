package app.supermorph.helper;

import app.morphe.patcher.patch.AppTarget;
import app.morphe.patcher.patch.ColorOption;
import app.morphe.patcher.patch.Compatibility;
import app.morphe.patcher.patch.FilePathOption;
import app.morphe.patcher.patch.FilesOption;
import app.morphe.patcher.patch.FloatRangeOption;
import app.morphe.patcher.patch.FloatSliderOption;
import app.morphe.patcher.patch.FolderOption;
import app.morphe.patcher.patch.ImageOption;
import app.morphe.patcher.patch.IntRangeOption;
import app.morphe.patcher.patch.IntSliderOption;
import app.morphe.patcher.patch.Option;
import app.morphe.patcher.patch.Patch;
import app.morphe.patcher.patch.PatchBundleManifest;
import app.morphe.patcher.patch.PatchBundleSignature;
import app.morphe.patcher.patch.PatchKt;

import kotlin.jvm.JvmClassMappingKt;
import kotlin.reflect.KClass;
import kotlin.reflect.KType;
import kotlin.reflect.KTypeProjection;

import java.io.File;
import java.io.PrintStream;
import java.nio.charset.StandardCharsets;
import java.util.ArrayList;
import java.util.Collection;
import java.util.Comparator;
import java.util.LinkedHashMap;
import java.util.List;
import java.util.Map;
import java.util.Set;

/**
 * Reads a Morphe patch bundle (.mpp) with the patcher inside morphe-desktop
 * and prints its metadata as JSON on stdout. Run with the desktop jar on the
 * classpath so the metadata always comes from the patcher that builds.
 *
 * <pre>java -cp morphe-desktop-all.jar:supermorph-helper.jar app.supermorph.helper.Main dump patches.mpp</pre>
 *
 * Exit codes: 0 ok, 1 failure (message on stderr), 2 usage.
 */
public final class Main {
    /** Bumped whenever the JSON shape changes; the server checks it. */
    static final int SCHEMA = 1;

    public static void main(String[] args) {
        if (args.length != 2 || !args[0].equals("dump")) {
            System.err.println("usage: dump <bundle.mpp>");
            System.exit(2);
        }
        // Patch loading may log to stdout; keep stdout for our JSON only.
        PrintStream out = new PrintStream(System.out, true, StandardCharsets.UTF_8);
        System.setOut(System.err);
        try {
            File bundle = new File(args[1]);
            if (!bundle.isFile()) throw new IllegalArgumentException("not a file: " + bundle);
            out.println(Json.write(dump(bundle)));
        } catch (Throwable t) {
            System.err.println("error: " + t);
            System.exit(1);
        }
    }

    static Map<String, Object> dump(File bundle) {
        Map<String, Object> root = new LinkedHashMap<>();
        root.put("schema", SCHEMA);

        // Signature first: an unsigned or tampered bundle is reported, not fatal.
        String signer = null;
        String signatureError = null;
        try {
            signer = PatchBundleSignature.INSTANCE.verify(bundle);
        } catch (Throwable t) {
            signatureError = String.valueOf(t.getMessage());
        }
        root.put("signer", signer);
        root.put("signatureError", signatureError);

        PatchBundleManifest manifest = PatchBundleManifest.of(bundle);
        Map<String, Object> m = new LinkedHashMap<>();
        if (manifest != null) {
            m.put("name", manifest.getName());
            m.put("version", manifest.getVersion());
            m.put("description", manifest.getDescription());
            m.put("source", manifest.getSource());
            m.put("author", manifest.getAuthor());
            m.put("website", manifest.getWebsite());
            m.put("license", manifest.getLicense());
            m.put("patcherVersion", manifest.getPatcherVersion());
            m.put("requiresNewerPatcher", manifest.requiresNewerPatcher());
        }
        root.put("manifest", manifest == null ? null : m);

        Set<Patch> loaded = PatchKt.loadPatchesFromJar(Set.of(bundle));
        List<Patch> patches = new ArrayList<>(loaded);
        patches.sort(Comparator.comparing(p -> String.valueOf(p.getName())));
        List<Object> list = new ArrayList<>();
        for (Patch p : patches) {
            if (p.getName() == null) continue; // unnamed patches are internal dependencies
            list.add(patch(p));
        }
        root.put("patches", list);
        return root;
    }

    static Map<String, Object> patch(Patch p) {
        Map<String, Object> o = new LinkedHashMap<>();
        o.put("name", p.getName());
        o.put("description", p.getDescription());
        o.put("default", p.getDefault());
        o.put("category", p.getCategory());

        List<Compatibility> compat = p.getCompatibility();
        if (compat == null) {
            o.put("compatiblePackages", null); // universal patch
        } else {
            List<Object> pkgs = new ArrayList<>();
            for (Compatibility c : compat) pkgs.add(compatibility(c));
            o.put("compatiblePackages", pkgs);
        }

        List<Object> deps = new ArrayList<>();
        for (Patch d : p.getDependencies()) if (d.getName() != null) deps.add(d.getName());
        o.put("dependencies", deps);

        List<Object> opts = new ArrayList<>();
        for (Option<?> opt : p.getOptions().values()) opts.add(option(opt));
        o.put("options", opts);
        return o;
    }

    static Map<String, Object> compatibility(Compatibility c) {
        Map<String, Object> o = new LinkedHashMap<>();
        o.put("packageName", c.getPackageName());
        o.put("name", c.getName());
        o.put("description", c.getDescription());
        o.put("apkFileType", c.getApkFileType());
        Integer color = c.getAppIconColor();
        o.put("appIconColor", color == null ? null : String.format("#%06X", color & 0xFFFFFF));
        o.put("formFactor", c.getFormFactor());
        o.put("signatures", c.getSignatures());
        List<AppTarget> targets = c.getTargets();
        if (targets == null) {
            o.put("targets", null); // any version
        } else {
            List<Object> ts = new ArrayList<>();
            for (AppTarget t : targets) {
                Map<String, Object> to = new LinkedHashMap<>();
                to.put("version", t.getVersion());
                to.put("versionCodes", t.getVersionCodes()); // ABI -> version code, may be null
                to.put("isExperimental", t.isExperimental());
                to.put("minSdk", t.getMinSdk());
                to.put("description", t.getDescription());
                ts.add(to);
            }
            o.put("targets", ts);
        }
        return o;
    }

    static Map<String, Object> option(Option<?> opt) {
        Map<String, Object> o = new LinkedHashMap<>();
        o.put("key", opt.getKey());
        o.put("title", opt.getTitle());
        o.put("description", opt.getDescription());
        o.put("required", opt.getRequired());
        o.put("type", typeName(opt.getType()));
        o.put("default", opt.getDefault());

        Map<String, ?> values = opt.getValues();
        if (values == null || values.isEmpty()) {
            o.put("values", null);
        } else {
            List<Object> presets = new ArrayList<>();
            for (Map.Entry<String, ?> e : values.entrySet()) {
                Map<String, Object> pv = new LinkedHashMap<>();
                pv.put("label", e.getKey());
                pv.put("value", e.getValue());
                presets.add(pv);
            }
            o.put("values", presets);
        }

        // Widget hints, mirroring the Android manager's explicit option kinds.
        String kind = null;
        if (opt instanceof ImageOption io) {
            kind = "Image";
            o.put("allowedExtensions", io.getAllowedExtensions());
            if (io.getRecommendedSize() != null) {
                o.put("recommendedSize", Map.of(
                        "width", io.getRecommendedSize().getWidth(),
                        "height", io.getRecommendedSize().getHeight()));
            }
        } else if (opt instanceof FilePathOption fo) {
            kind = "FilePath";
            o.put("allowedExtensions", fo.getAllowedExtensions());
        } else if (opt instanceof FilesOption fo) {
            kind = "Files";
            o.put("allowedExtensions", fo.getAllowedExtensions());
        } else if (opt instanceof FolderOption) {
            kind = "Folder";
        } else if (opt instanceof ColorOption) {
            kind = "Color";
        } else if (opt instanceof IntSliderOption s) {
            kind = "IntSlider";
            o.put("min", s.getMin());
            o.put("max", s.getMax());
            o.put("step", s.getStep());
        } else if (opt instanceof FloatSliderOption s) {
            kind = "FloatSlider";
            o.put("min", s.getMin());
            o.put("max", s.getMax());
            o.put("step", s.getStep());
        } else if (opt instanceof IntRangeOption s) {
            kind = "IntRange";
            o.put("min", s.getMin());
            o.put("max", s.getMax());
            o.put("step", s.getStep());
        } else if (opt instanceof FloatRangeOption s) {
            kind = "FloatRange";
            o.put("min", s.getMin());
            o.put("max", s.getMax());
            o.put("step", s.getStep());
        }
        o.put("kind", kind);
        return o;
    }

    /**
     * Kotlin-style name for an option type ("Boolean", "Int", "String",
     * "List<String>", ...), with "?" when nullable. Built from the classifier
     * because toString() needs kotlin-reflect, which the desktop jar lacks.
     */
    static String typeName(KType type) {
        if (type == null) return null;
        String base;
        if (type.getClassifier() instanceof KClass<?> k) {
            Class<?> c = JvmClassMappingKt.getJavaObjectType(k);
            base = switch (c.getName()) {
                case "java.lang.Boolean" -> "Boolean";
                case "java.lang.Integer" -> "Int";
                case "java.lang.Long" -> "Long";
                case "java.lang.Float" -> "Float";
                case "java.lang.Double" -> "Double";
                case "java.lang.String" -> "String";
                case "java.util.List", "java.util.Collection", "java.lang.Iterable" -> "List";
                case "java.util.Set" -> "Set";
                default -> c.getSimpleName();
            };
            List<KTypeProjection> args = type.getArguments();
            if (!args.isEmpty()) {
                List<String> names = new ArrayList<>();
                for (KTypeProjection a : args) names.add(a.getType() == null ? "*" : typeName(a.getType()));
                base += "<" + String.join(", ", names) + ">";
            }
        } else {
            base = String.valueOf(type.getClassifier());
        }
        return type.isMarkedNullable() ? base + "?" : base;
    }

    /** Minimal JSON writer for maps, lists, strings, numbers, booleans and enums. */
    static final class Json {
        static String write(Object v) {
            StringBuilder sb = new StringBuilder();
            value(sb, v);
            return sb.toString();
        }

        private static void value(StringBuilder sb, Object v) {
            if (v == null) {
                sb.append("null");
            } else if (v instanceof Boolean b) {
                sb.append(b);
            } else if (v instanceof Double d && !Double.isFinite(d)) {
                sb.append("null");
            } else if (v instanceof Float f && !Float.isFinite(f)) {
                sb.append("null");
            } else if (v instanceof Number n) {
                sb.append(n);
            } else if (v instanceof Enum<?> e) {
                string(sb, e.name());
            } else if (v instanceof Map<?, ?> m) {
                sb.append('{');
                boolean first = true;
                for (Map.Entry<?, ?> e : m.entrySet()) {
                    if (!first) sb.append(',');
                    first = false;
                    string(sb, String.valueOf(e.getKey()));
                    sb.append(':');
                    value(sb, e.getValue());
                }
                sb.append('}');
            } else if (v instanceof Collection<?> c) {
                sb.append('[');
                boolean first = true;
                for (Object x : c) {
                    if (!first) sb.append(',');
                    first = false;
                    value(sb, x);
                }
                sb.append(']');
            } else if (v instanceof Object[] a) {
                value(sb, List.of(a));
            } else {
                string(sb, v.toString());
            }
        }

        private static void string(StringBuilder sb, String s) {
            sb.append('"');
            for (int i = 0; i < s.length(); i++) {
                char c = s.charAt(i);
                switch (c) {
                    case '"' -> sb.append("\\\"");
                    case '\\' -> sb.append("\\\\");
                    case '\n' -> sb.append("\\n");
                    case '\r' -> sb.append("\\r");
                    case '\t' -> sb.append("\\t");
                    default -> {
                        if (c < 0x20) sb.append(String.format("\\u%04x", (int) c));
                        else sb.append(c);
                    }
                }
            }
            sb.append('"');
        }
    }
}
