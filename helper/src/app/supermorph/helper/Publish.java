package app.supermorph.helper;

import app.morphe.patcher.apk.ApkSigner;
import app.morphe.patcher.apk.ApkUtils;

import com.android.tools.build.apkzlib.zip.ZFile;
import com.reandroid.arsc.chunk.xml.AndroidManifestBlock;
import com.reandroid.arsc.chunk.xml.ResXmlAttribute;
import com.reandroid.arsc.value.DataType;

import jdk.security.jarsigner.JarSigner;

import java.io.ByteArrayInputStream;
import java.io.File;
import java.io.FileInputStream;
import java.io.FileOutputStream;
import java.io.InputStream;
import java.io.OutputStream;
import java.nio.charset.StandardCharsets;
import java.nio.file.Files;
import java.nio.file.StandardCopyOption;
import java.security.KeyStore;
import java.security.MessageDigest;
import java.security.PrivateKey;
import java.security.Signature;
import java.security.cert.X509Certificate;
import java.security.cert.CertificateFactory;
import java.util.ArrayList;
import java.util.Collections;
import java.util.HexFormat;
import java.util.Enumeration;
import java.util.LinkedHashMap;
import java.util.List;
import java.util.Map;
import java.util.TreeSet;
import java.util.zip.ZipEntry;
import java.util.zip.ZipFile;
import java.util.zip.ZipOutputStream;

/** Finishing patched APKs and signing F-Droid repo indexes. */
final class Publish {
    private Publish() {}

    /** android:versionCode */
    private static final int VERSION_CODE_ATTR = 0x0101021b;

    /**
     * Sets the version code of an unsigned APK (when {@code versionCode} is
     * not null), signs it as morphe-desktop would, and describes the result.
     * The app icon, if it has a PNG or WebP one, is written next to {@code out}
     * and named in {@code icon}.
     */
    static Map<String, Object> finish(File in, File out, Integer versionCode, Keys keys) throws Exception {
        File copy = new File(out.getAbsoluteFile().getParentFile(), "versioned-" + in.getName());
        try {
            File source = in;
            if (versionCode != null) {
                Files.copy(in.toPath(), copy.toPath(), StandardCopyOption.REPLACE_EXISTING);
                AndroidManifestBlock manifest = manifest(copy);
                ResXmlAttribute attr = manifest.getManifestElement().searchAttributeByResourceId(VERSION_CODE_ATTR);
                if (attr == null) throw new IllegalArgumentException("the APK's manifest has no versionCode");
                // A literal number; anything else (a resource reference) isn't safe to overwrite.
                if (attr.getDataType() != DataType.DEC && attr.getDataType() != DataType.HEX) {
                    throw new IllegalArgumentException("the APK's versionCode is not a plain number (" + attr.getDataType() + ")");
                }
                attr.setDataType(DataType.DEC);
                attr.setData(versionCode);
                manifest.refreshFull();
                // Only the manifest changes; the other entries keep their place and alignment.
                try (ZFile zip = ZFile.openReadWrite(copy, ApkUtils.INSTANCE.getZFileOptions$morphe_patcher())) {
                    zip.add("AndroidManifest.xml", new ByteArrayInputStream(manifest.getBytes()));
                }
                source = copy;
            }
            ApkUtils.INSTANCE.signApk(
                    source, out, keys.alias, new ApkUtils.KeyStoreDetails(keys.keystore, keys.password, keys.alias, keys.keyPassword));
        } finally {
            copy.delete();
        }
        Map<String, Object> info = describe(out);
        if (versionCode != null && !versionCode.equals(info.get("versionCode"))) {
            throw new IllegalStateException("the version code was not changed");
        }
        String icon = null;
        try {
            icon = Icons.extract(out, manifest(out), out.getAbsoluteFile().getParentFile(), out.getName() + ".icon");
        } catch (Exception e) {
            // The repo shows a default icon; not a reason to fail the build.
            System.err.println("no app icon: " + e);
        }
        info.put("icon", icon);
        return info;
    }

    /** What an F-Droid index needs to know about a finished APK. */
    static Map<String, Object> describe(File apk) throws Exception {
        AndroidManifestBlock m = manifest(apk);
        Map<String, Object> root = new LinkedHashMap<>();
        root.put("schema", Main.SCHEMA);
        root.put("packageName", m.getPackageName());
        root.put("versionName", m.getVersionName());
        root.put("versionCode", m.getVersionCode());
        root.put("minSdk", m.getMinSdkVersion());
        root.put("targetSdk", m.getTargetSdkVersion());
        root.put("permissions", new ArrayList<>(new TreeSet<>(m.getUsesPermissions())));
        TreeSet<String> abis = new TreeSet<>();
        try (ZipFile zip = new ZipFile(apk)) {
            Enumeration<? extends ZipEntry> entries = zip.entries();
            while (entries.hasMoreElements()) {
                String[] parts = entries.nextElement().getName().split("/");
                if (parts.length == 3 && parts[0].equals("lib")) abis.add(parts[1]);
            }
        }
        root.put("nativecode", new ArrayList<>(abis));
        int minSdk = m.getMinSdkVersion() == null ? 21 : m.getMinSdkVersion();
        root.put("signers", Main.signers(apk, minSdk));
        return root;
    }

    /**
     * Writes a jar holding {@code file} as {@code entryName}, signed with the
     * keystore's key (JAR signing, SHA-256), as F-Droid clients verify.
     */
    static Map<String, Object> signJar(File file, String entryName, File out, Keys keys) throws Exception {
        ApkSigner.PrivateKeyCertificatePair pair = keys.pair();

        File unsigned = new File(out.getAbsoluteFile().getParentFile(), "unsigned-" + out.getName());
        try {
            try (ZipOutputStream zip = new ZipOutputStream(new FileOutputStream(unsigned))) {
                zip.putNextEntry(new ZipEntry(entryName));
                Files.copy(file.toPath(), zip);
                zip.closeEntry();
            }
            JarSigner.Builder builder = new JarSigner.Builder(
                            pair.getPrivateKey(),
                            CertificateFactory.getInstance("X.509").generateCertPath(List.of(pair.getCertificate())))
                    .digestAlgorithm("SHA-256")
                    .signerName("SIGNER");
            // What fdroidserver's signer gives RSA keys; the JDK would pick SHA384 for big ones.
            if (pair.getPrivateKey().getAlgorithm().equals("RSA")) builder.signatureAlgorithm("SHA256withRSA");
            try (ZipFile zip = new ZipFile(unsigned); OutputStream os = new FileOutputStream(out)) {
                builder.build().sign(zip, os);
            }
        } finally {
            unsigned.delete();
        }
        Map<String, Object> root = new LinkedHashMap<>();
        root.put("schema", Main.SCHEMA);
        root.put("certificateSha256", java.util.HexFormat.of().formatHex(
                java.security.MessageDigest.getInstance("SHA-256").digest(pair.getCertificate().getEncoded())));
        return root;
    }

    /** A key in a keystore, and the passwords that open them. */
    record Keys(File keystore, String alias, String password, String keyPassword) {
        /** From the environment: SUPERMORPH_KEYSTORE_PASSWORD, and SUPERMORPH_KEY_PASSWORD when the key's differs. */
        static Keys fromEnv(File keystore, String alias) {
            String password = System.getenv("SUPERMORPH_KEYSTORE_PASSWORD");
            if (password == null || password.isEmpty()) throw new IllegalArgumentException("SUPERMORPH_KEYSTORE_PASSWORD is not set");
            String keyPassword = System.getenv("SUPERMORPH_KEY_PASSWORD");
            return new Keys(keystore, alias, password, keyPassword == null || keyPassword.isEmpty() ? password : keyPassword);
        }

        KeyStore load() throws Exception {
            if (!keystore.isFile()) throw new IllegalArgumentException("not a file: " + keystore);
            try (InputStream is = new FileInputStream(keystore)) {
                return ApkSigner.INSTANCE.readKeyStore(is, password);
            } catch (java.io.IOException e) {
                throw new IllegalArgumentException("can't open the keystore: wrong password or not a PKCS12, JKS or BKS keystore");
            }
        }

        ApkSigner.PrivateKeyCertificatePair pair() throws Exception {
            return pair(load());
        }

        ApkSigner.PrivateKeyCertificatePair pair(KeyStore ks) throws Exception {
            try {
                return ApkSigner.INSTANCE.readPrivateKeyCertificatePair(ks, alias, keyPassword);
            } catch (Exception e) {
                // Kotlin code: the checked exception isn't declared.
                if (e instanceof java.security.UnrecoverableKeyException) {
                    throw new IllegalArgumentException("wrong password for the key " + alias);
                }
                throw e;
            }
        }
    }

    /**
     * Checks a keystore can sign: opens it, finds the key ({@code alias},
     * or its only key when null), and signs and verifies a test message.
     */
    static Map<String, Object> checkKeystore(Keys keys) throws Exception {
        KeyStore ks = keys.load();
        String alias = keys.alias().equals("-") ? null : keys.alias();
        if (alias == null) {
            List<String> found = new ArrayList<>();
            for (String a : Collections.list(ks.aliases())) if (ks.isKeyEntry(a)) found.add(a);
            if (found.size() != 1) {
                throw new IllegalArgumentException("the keystore has " + found.size() + " keys (" + String.join(", ", found) + "); name the alias");
            }
            alias = found.get(0);
        } else if (!ks.isKeyEntry(alias)) {
            throw new IllegalArgumentException("the keystore has no key named " + alias);
        }
        ApkSigner.PrivateKeyCertificatePair pair = new Keys(keys.keystore(), alias, keys.password(), keys.keyPassword()).pair(ks);
        PrivateKey key = pair.getPrivateKey();
        X509Certificate cert = pair.getCertificate();
        String algorithm = switch (key.getAlgorithm()) {
            case "RSA" -> "SHA256withRSA";
            case "EC" -> "SHA256withECDSA";
            case "DSA" -> "SHA256withDSA";
            default -> throw new IllegalArgumentException("unsupported key type " + key.getAlgorithm());
        };
        byte[] message = "SuperMorph".getBytes(StandardCharsets.UTF_8);
        Signature signer = Signature.getInstance(algorithm);
        signer.initSign(key);
        signer.update(message);
        byte[] signature = signer.sign();
        Signature verifier = Signature.getInstance(algorithm);
        verifier.initVerify(cert.getPublicKey());
        verifier.update(message);
        if (!verifier.verify(signature)) throw new IllegalArgumentException("the key does not match its certificate");
        Map<String, Object> root = new LinkedHashMap<>();
        root.put("schema", Main.SCHEMA);
        root.put("alias", alias);
        root.put("keyAlgorithm", key.getAlgorithm());
        root.put("certificateSha256", HexFormat.of().formatHex(MessageDigest.getInstance("SHA-256").digest(cert.getEncoded())));
        root.put("subject", cert.getSubjectX500Principal().getName());
        root.put("notAfter", cert.getNotAfter().getTime() / 1000);
        return root;
    }

    private static AndroidManifestBlock manifest(File apk) throws Exception {
        try (ZipFile zip = new ZipFile(apk)) {
            ZipEntry e = zip.getEntry("AndroidManifest.xml");
            if (e == null) throw new IllegalArgumentException(apk.getName() + " has no AndroidManifest.xml");
            try (InputStream in = zip.getInputStream(e)) {
                return AndroidManifestBlock.load(in);
            }
        }
    }
}
