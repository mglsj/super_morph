package app.supermorph.helper;

import app.morphe.engine.apk.ApkInspectionResult;
import app.morphe.engine.apk.ApkInspector;
import app.morphe.engine.apk.BundleFormats;
import app.morphe.patcher.apk.ApkSigner;
import app.morphe.patcher.apk.ApkUtils;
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
import java.io.FileOutputStream;
import java.io.InputStream;
import java.nio.file.Files;
import java.nio.file.StandardCopyOption;
import java.util.Enumeration;
import java.util.LinkedHashSet;
import java.util.zip.ZipEntry;
import java.util.zip.ZipFile;
import java.io.OutputStream;
import java.security.MessageDigest;
import java.security.cert.X509Certificate;
import java.util.Date;
import java.util.HexFormat;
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
 * Reads Morphe patch bundles and APKs with the code inside morphe-desktop
 * and prints JSON on stdout. Run with the desktop jar on the classpath so
 * the answers always come from the patcher that builds.
 *
 * <pre>
 * java -cp morphe-desktop-all.jar:supermorph-helper.jar app.supermorph.helper.Main dump patches.mpp
 * java -cp morphe-desktop-all.jar:supermorph-helper.jar app.supermorph.helper.Main inspect app.apk
 * SUPERMORPH_KEYSTORE_PASSWORD=… java -cp … app.supermorph.helper.Main new-keystore out.keystore Alias
 * SUPERMORPH_KEYSTORE_PASSWORD=… java -cp … app.supermorph.helper.Main finish unsigned.apk out.apk <versionCode|keep> app.keystore Alias
 * SUPERMORPH_KEYSTORE_PASSWORD=… java -cp … app.supermorph.helper.Main sign-jar index-v1.json index-v1.json index-v1.jar repo.keystore Alias
 * SUPERMORPH_KEYSTORE_PASSWORD=… java -cp … app.supermorph.helper.Main check-keystore uploaded.keystore <alias|->
 * (finish, sign-jar and check-keystore also read SUPERMORPH_KEY_PASSWORD when the key has its own password)
 * </pre>
 *
 * Exit codes: 0 ok, 1 failure (message on stderr), 2 usage.
 */
public final class Main {
    /** Bumped whenever the JSON shape changes; the server checks it. */
    static final int SCHEMA = 3;

    public static void main(String[] args) {
        boolean ok = switch (args.length > 0 ? args[0] : "") {
            case "dump", "inspect" -> args.length == 2;
            case "new-keystore", "check-keystore" -> args.length == 3;
            case "finish", "sign-jar" -> args.length == 6;
            default -> false;
        };
        if (!ok) {
            System.err.println("usage: dump <bundle.mpp> | inspect <app.apk|apkm|xapk|apks> | new-keystore <out> <alias> | finish <in.apk> <out.apk> <versionCode|keep> <keystore> <alias> | sign-jar <file> <entry> <out.jar> <keystore> <alias> | check-keystore <keystore> <alias|->");
            System.exit(2);
        }
        System.setProperty("java.awt.headless", "true");
        // Patch loading may log to stdout; keep stdout for our JSON only.
        PrintStream out = new PrintStream(System.out, true, StandardCharsets.UTF_8);
        System.setOut(System.err);
        try {
            File file = new File(args[1]);
            Map<String, Object> result;
            String password = System.getenv("SUPERMORPH_KEYSTORE_PASSWORD");
            if (args[0].equals("new-keystore")) {
                result = newKeystore(file, args[2], password);
            } else if (args[0].equals("finish")) {
                Integer code = args[3].equals("keep") ? null : Integer.valueOf(args[3]);
                result = Publish.finish(file, new File(args[2]), code, Publish.Keys.fromEnv(new File(args[4]), args[5]));
            } else if (args[0].equals("sign-jar")) {
                result = Publish.signJar(file, args[2], new File(args[3]), Publish.Keys.fromEnv(new File(args[4]), args[5]));
            } else if (args[0].equals("check-keystore")) {
                Publish.Keys keys = Publish.Keys.fromEnv(file, args[2]);
                result = Publish.checkKeystore(file, args[2].equals("-") ? null : args[2], keys.password(), keys.keyPassword());
            } else {
                if (!file.isFile()) throw new IllegalArgumentException("not a file: " + file);
                result = args[0].equals("dump") ? dump(file) : inspect(file);
            }
            out.println(Json.write(result));
        } catch (Throwable t) {
            System.err.println("error: " + t);
            System.exit(1);
        }
    }

    /**
     * Writes a new signing keystore in the format morphe-desktop reads (its
     * own signer makes it), with one entry protected by the store password.
     */
    static Map<String, Object> newKeystore(File out, String alias, String password) throws Exception {
        if (password == null || password.isEmpty()) throw new IllegalArgumentException("SUPERMORPH_KEYSTORE_PASSWORD is not set");
        if (out.exists()) throw new IllegalArgumentException("already exists: " + out);
        // Android only checks validity at install time; make it outlive the app.
        Date validUntil = new Date(System.currentTimeMillis() + 100L * 365 * 24 * 3600 * 1000);
        ApkSigner.PrivateKeyCertificatePair pair = ApkSigner.INSTANCE.newPrivateKeyCertificatePair(alias, validUntil);
        try (OutputStream os = new FileOutputStream(out)) {
            ApkSigner.INSTANCE.writeKeyStore(os, password, Map.of(alias, pair));
        }
        X509Certificate cert = pair.getCertificate();
        Map<String, Object> root = new LinkedHashMap<>();
        root.put("schema", SCHEMA);
        root.put("certificateSha256", HexFormat.of().formatHex(MessageDigest.getInstance("SHA-256").digest(cert.getEncoded())));
        root.put("subject", cert.getSubjectX500Principal().getName());
        root.put("notAfter", cert.getNotAfter().getTime() / 1000);
        return root;
    }

    /** Package, version and architectures of an APK or split-APK bundle. */
    static Map<String, Object> inspect(File apk) throws Exception {
        if (!BundleFormats.INSTANCE.isApkOrBundle(apk)) {
            throw new IllegalArgumentException("not one of " + BundleFormats.INSTANCE.getSUPPORTED_EXTENSIONS());
        }
        ApkInspectionResult r = ApkInspector.INSTANCE.inspect(apk);
        if (r == null) throw new IllegalArgumentException("could not read " + apk.getName() + " as an Android app");
        Map<String, Object> root = new LinkedHashMap<>();
        root.put("schema", SCHEMA);
        root.put("packageName", r.getPackageName());
        root.put("versionName", r.getVersionName());
        root.put("versionCode", r.getVersionCode());
        root.put("minSdk", r.getMinSdkVersion());
        root.put("label", r.getApplicationLabel());
        root.put("architectures", r.getArchitectures().stream().sorted().toList());
        root.put("isBundle", r.isBundle());
        root.put("signers", signers(apk, r.getMinSdkVersion() == null ? 21 : r.getMinSdkVersion()));
        return root;
    }

    /**
     * SHA-256 (hex) of the verified signing certificates (with rotation
     * lineage) of an APK, or of every APK in a bundle, which must agree.
     */
    static List<String> signers(File file, int minSdk) throws Exception {
        if (file.getName().toLowerCase().endsWith(".apk")) return certHashes(file, minSdk, file.getName());
        List<String> common = null;
        File tmp = Files.createTempDirectory("sm-inspect").toFile();
        try (ZipFile zip = new ZipFile(file)) {
            Enumeration<? extends ZipEntry> entries = zip.entries();
            int n = 0;
            while (entries.hasMoreElements()) {
                ZipEntry e = entries.nextElement();
                if (e.isDirectory() || !e.getName().toLowerCase().endsWith(".apk")) continue;
                File part = new File(tmp, (n++) + ".apk");
                try (InputStream in = zip.getInputStream(e)) {
                    Files.copy(in, part.toPath(), StandardCopyOption.REPLACE_EXISTING);
                }
                List<String> hashes;
                try {
                    hashes = certHashes(part, minSdk, e.getName());
                } finally {
                    part.delete();
                }
                if (common == null) common = hashes;
                else if (!common.equals(hashes)) throw new IllegalArgumentException(e.getName() + " is signed by a different key than the other APKs");
            }
        } finally {
            tmp.delete();
        }
        if (common == null) throw new IllegalArgumentException("no APKs inside " + file.getName());
        return common;
    }

    static List<String> certHashes(File apk, int minSdk, String name) throws Exception {
        List<X509Certificate> certs = ApkUtils.INSTANCE.verifiedSigningCertificates(apk, minSdk);
        if (certs.isEmpty()) throw new IllegalArgumentException(name + " has no valid signature");
        Set<String> out = new LinkedHashSet<>();
        MessageDigest sha = MessageDigest.getInstance("SHA-256");
        for (X509Certificate c : certs) out.add(HexFormat.of().formatHex(sha.digest(c.getEncoded())));
        return new ArrayList<>(out);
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
