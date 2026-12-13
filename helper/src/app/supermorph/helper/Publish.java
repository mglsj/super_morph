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
import java.nio.file.Files;
import java.nio.file.StandardCopyOption;
import java.security.KeyStore;
import java.security.cert.CertificateFactory;
import java.util.ArrayList;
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
     */
    static Map<String, Object> finish(File in, File out, Integer versionCode, File keystore, String alias, String password)
            throws Exception {
        requirePassword(password);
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
            ApkUtils.INSTANCE.signApk(source, out, alias, new ApkUtils.KeyStoreDetails(keystore, password, alias, password));
        } finally {
            copy.delete();
        }
        Map<String, Object> info = describe(out);
        if (versionCode != null && !versionCode.equals(info.get("versionCode"))) {
            throw new IllegalStateException("the version code was not changed");
        }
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
    static Map<String, Object> signJar(File file, String entryName, File out, File keystore, String alias, String password)
            throws Exception {
        requirePassword(password);
        KeyStore ks;
        try (InputStream is = new FileInputStream(keystore)) {
            ks = ApkSigner.INSTANCE.readKeyStore(is, password);
        }
        ApkSigner.PrivateKeyCertificatePair pair = ApkSigner.INSTANCE.readPrivateKeyCertificatePair(ks, alias, password);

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

    private static void requirePassword(String password) {
        if (password == null || password.isEmpty()) throw new IllegalArgumentException("SUPERMORPH_KEYSTORE_PASSWORD is not set");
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
