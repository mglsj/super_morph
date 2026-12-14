package app.supermorph.helper;

import com.reandroid.arsc.chunk.TableBlock;
import com.reandroid.arsc.chunk.xml.AndroidManifestBlock;
import com.reandroid.arsc.chunk.xml.ResXmlAttribute;
import com.reandroid.arsc.chunk.xml.ResXmlDocument;
import com.reandroid.arsc.chunk.xml.ResXmlElement;
import com.reandroid.arsc.item.StringItem;
import com.reandroid.arsc.model.ResourceEntry;
import com.reandroid.arsc.value.DataType;
import com.reandroid.arsc.value.Entry;
import com.reandroid.arsc.value.ResValue;

import java.awt.Color;
import java.awt.Graphics2D;
import java.awt.RenderingHints;
import java.awt.geom.RoundRectangle2D;
import java.awt.image.BufferedImage;
import java.io.File;
import java.io.InputStream;
import java.nio.file.Files;
import java.nio.file.StandardCopyOption;
import java.util.ArrayDeque;
import java.util.ArrayList;
import java.util.HashSet;
import java.util.List;
import java.util.Set;
import java.util.zip.ZipEntry;
import java.util.zip.ZipFile;

import javax.imageio.ImageIO;

/**
 * The app's launcher icon, for the F-Droid repo: the densest PNG or WebP its
 * manifest's icon resource has, copied as is; else, for an adaptive icon
 * whose layers are PNGs or colours, the layers drawn into one PNG (the
 * visible middle, rounded). Vector-only icons give none.
 */
final class Icons {
    /** android:drawable */
    private static final int DRAWABLE_ATTR = 0x01010199;
    /** ResConfig densities for anydpi and nodpi. */
    private static final int DENSITY_ANY = 0xfffe, DENSITY_NONE = 0xffff;

    private final ZipFile zip;
    private final TableBlock table;

    private Icons(ZipFile zip, TableBlock table) {
        this.zip = zip;
        this.table = table;
    }

    /** Writes the icon to {@code dir/<name>.<ext>} and returns that file name, or null. */
    static String extract(File apk, AndroidManifestBlock manifest, File dir, String name) throws Exception {
        int id = manifest.getIconResourceId();
        if (id == 0) return null;
        try (ZipFile zip = new ZipFile(apk)) {
            ZipEntry arsc = zip.getEntry("resources.arsc");
            if (arsc == null) return null;
            TableBlock table;
            try (InputStream is = zip.getInputStream(arsc)) {
                table = TableBlock.load(is);
            }
            Icons icons = new Icons(zip, table);
            Value raster = icons.densest(id, true);
            if (raster != null) {
                String file = name + raster.path.substring(raster.path.lastIndexOf('.')).toLowerCase();
                try (InputStream is = zip.getInputStream(zip.getEntry(raster.path))) {
                    Files.copy(is, new File(dir, file).toPath(), StandardCopyOption.REPLACE_EXISTING);
                }
                return file;
            }
            BufferedImage drawn = icons.adaptive(id);
            if (drawn == null) return null;
            String file = name + ".png";
            ImageIO.write(drawn, "png", new File(dir, file));
            return file;
        }
    }

    /** One value of a resource: a file path or a colour, and its density. */
    private record Value(String path, Integer color, int density) {}

    /** Every value of resource {@code id}, following references. */
    private List<Value> values(int id) {
        List<Value> out = new ArrayList<>();
        ArrayDeque<Integer> ids = new ArrayDeque<>(List.of(id));
        Set<Integer> seen = new HashSet<>(ids);
        while (!ids.isEmpty()) {
            ResourceEntry res = table.getResource(ids.pop());
            if (res == null) continue;
            for (Entry e : res) {
                if (e == null || e.isNull() || e.isComplex()) continue;
                ResValue v = e.getResValue();
                if (v == null) continue;
                DataType type = v.getDataType();
                int density = e.getResConfig() == null ? 0 : e.getResConfig().getDensityValue();
                if (density == 0) density = 160;
                if (density == DENSITY_ANY || density == DENSITY_NONE) density = 1;
                if (type == DataType.REFERENCE) {
                    if (seen.add(v.getData())) ids.add(v.getData());
                } else if (type == DataType.STRING) {
                    StringItem s = v.getDataAsPoolString();
                    if (s != null && s.get() != null && zip.getEntry(s.get()) != null) out.add(new Value(s.get(), null, density));
                } else if (isColor(type)) {
                    out.add(new Value(null, v.getData(), density));
                }
            }
        }
        return out;
    }

    private static boolean isColor(DataType type) {
        return type == DataType.COLOR_ARGB8 || type == DataType.COLOR_RGB8
                || type == DataType.COLOR_ARGB4 || type == DataType.COLOR_RGB4;
    }

    /** The densest file value; with {@code raster}, only PNG and WebP (not 9-patch). */
    private Value densest(int id, boolean raster) {
        Value best = null;
        for (Value v : values(id)) {
            if (v.path == null) continue;
            String p = v.path.toLowerCase();
            boolean isRaster = (p.endsWith(".png") || p.endsWith(".webp")) && !p.endsWith(".9.png");
            if (raster != isRaster) continue;
            if (best == null || v.density > best.density) best = v;
        }
        return best;
    }

    /** An adaptive icon's background and foreground drawn together, or null. */
    private BufferedImage adaptive(int id) throws Exception {
        Value xml = densest(id, false);
        if (xml == null || !xml.path.toLowerCase().endsWith(".xml")) return null;
        ResXmlDocument doc = new ResXmlDocument();
        try (InputStream is = zip.getInputStream(zip.getEntry(xml.path))) {
            doc.readBytes(is);
        }
        ResXmlElement root = doc.getDocumentElement();
        if (root == null || !"adaptive-icon".equals(root.getName())) return null;
        Object background = null, foreground = null;
        for (ResXmlElement child : (Iterable<ResXmlElement>) root::getElements) {
            if (!"background".equals(child.getName()) && !"foreground".equals(child.getName())) continue;
            Object layer = layer(child);
            if (layer == null) return null;
            if ("background".equals(child.getName())) background = layer;
            else foreground = layer;
        }
        if (foreground == null) return null;
        int size = 432;
        if (foreground instanceof BufferedImage f) size = f.getWidth();
        else if (background instanceof BufferedImage b) size = b.getWidth();

        BufferedImage full = new BufferedImage(size, size, BufferedImage.TYPE_INT_ARGB);
        Graphics2D g = full.createGraphics();
        g.setRenderingHint(RenderingHints.KEY_INTERPOLATION, RenderingHints.VALUE_INTERPOLATION_BICUBIC);
        for (Object layer : new Object[] {background, foreground}) {
            if (layer instanceof Color c) {
                g.setColor(c);
                g.fillRect(0, 0, size, size);
            } else if (layer instanceof BufferedImage img) {
                g.drawImage(img, 0, 0, size, size, null);
            }
        }
        g.dispose();

        // Launchers show the middle 72 of the 108dp layers, masked to a shape.
        int inset = size / 6, visible = size - 2 * inset;
        BufferedImage icon = new BufferedImage(visible, visible, BufferedImage.TYPE_INT_ARGB);
        Graphics2D out = icon.createGraphics();
        out.setRenderingHint(RenderingHints.KEY_ANTIALIASING, RenderingHints.VALUE_ANTIALIAS_ON);
        out.setClip(new RoundRectangle2D.Float(0, 0, visible, visible, visible * 0.45f, visible * 0.45f));
        out.drawImage(full, -inset, -inset, null);
        out.dispose();
        return icon;
    }

    /** A layer's drawable: a colour or a decoded PNG; null when it is neither (a vector, WebP). */
    private Object layer(ResXmlElement element) throws Exception {
        ResXmlAttribute attr = element.searchAttributeByResourceId(DRAWABLE_ATTR);
        if (attr == null) return null;
        if (isColor(attr.getDataType())) return new Color(attr.getData(), true);
        if (attr.getDataType() != DataType.REFERENCE) return null;
        List<Value> values = values(attr.getData());
        for (Value v : values) if (v.color != null) return new Color(v.color, true);
        Value best = null;
        for (Value v : values) {
            if (v.path != null && v.path.toLowerCase().endsWith(".png") && !v.path.toLowerCase().endsWith(".9.png")
                    && (best == null || v.density > best.density)) best = v;
        }
        if (best == null) return null;
        try (InputStream is = zip.getInputStream(zip.getEntry(best.path))) {
            return ImageIO.read(is);
        }
    }
}
