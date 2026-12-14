package app.supermorph.helper;

import com.reandroid.arsc.chunk.xml.ResXmlAttribute;
import com.reandroid.arsc.chunk.xml.ResXmlElement;
import com.reandroid.arsc.value.DataType;

import java.awt.BasicStroke;
import java.awt.Color;
import java.awt.Graphics2D;
import java.awt.LinearGradientPaint;
import java.awt.MultipleGradientPaint;
import java.awt.Paint;
import java.awt.RadialGradientPaint;
import java.awt.RenderingHints;
import java.awt.Shape;
import java.awt.geom.AffineTransform;
import java.awt.geom.Path2D;
import java.awt.geom.Point2D;
import java.awt.image.BufferedImage;
import java.util.ArrayList;
import java.util.List;
import java.util.function.Function;

/**
 * Draws an Android vector drawable ({@code <vector>}): groups with their
 * transforms, clip paths, and paths filled or stroked with a colour or a
 * linear/radial gradient. Enough for launcher icons; animations, trim and
 * theme attributes are ignored.
 */
final class Vectors {
    /** What a fill or stroke attribute refers to: a colour, or a {@code <gradient>} element. */
    interface Paints extends Function<ResXmlAttribute, Object> {}

    private final Paints paints;

    private Vectors(Paints paints) {
        this.paints = paints;
    }

    /** The vector drawn into a {@code size}×{@code size} image. */
    static BufferedImage draw(ResXmlElement vector, int size, Paints paints) {
        float vw = number(vector, "viewportWidth", 0), vh = number(vector, "viewportHeight", 0);
        if (vw <= 0 || vh <= 0) throw new IllegalArgumentException("vector without a viewport");
        BufferedImage image = new BufferedImage(size, size, BufferedImage.TYPE_INT_ARGB);
        Graphics2D g = image.createGraphics();
        g.setRenderingHint(RenderingHints.KEY_ANTIALIASING, RenderingHints.VALUE_ANTIALIAS_ON);
        g.setRenderingHint(RenderingHints.KEY_STROKE_CONTROL, RenderingHints.VALUE_STROKE_PURE);
        g.scale(size / vw, size / vh);
        new Vectors(paints).children(g, vector, number(vector, "alpha", 1));
        g.dispose();
        return image;
    }

    private void children(Graphics2D g, ResXmlElement parent, float alpha) {
        Shape clip = g.getClip();
        for (ResXmlElement e : (Iterable<ResXmlElement>) parent::getElements) {
            switch (e.getName()) {
                case "group" -> group(g, e, alpha);
                case "clip-path" -> {
                    String data = text(e, "pathData");
                    if (data != null) g.clip(path(data, 0));
                }
                case "path" -> path(g, e, alpha);
                default -> {}
            }
        }
        g.setClip(clip);
    }

    private void group(Graphics2D g, ResXmlElement e, float alpha) {
        AffineTransform saved = g.getTransform();
        float px = number(e, "pivotX", 0), py = number(e, "pivotY", 0);
        // Android: translate, then about the pivot rotate and scale.
        g.translate(number(e, "translateX", 0) + px, number(e, "translateY", 0) + py);
        g.rotate(Math.toRadians(number(e, "rotation", 0)));
        g.scale(number(e, "scaleX", 1), number(e, "scaleY", 1));
        g.translate(-px, -py);
        children(g, e, alpha);
        g.setTransform(saved);
    }

    private void path(Graphics2D g, ResXmlElement e, float alpha) {
        String data = text(e, "pathData");
        if (data == null) return;
        Path2D shape = path(data, (int) number(e, "fillType", 0));
        Paint fill = paint(e.searchAttributeByName("fillColor"), alpha * number(e, "fillAlpha", 1));
        if (fill != null) {
            g.setPaint(fill);
            g.fill(shape);
        }
        Paint stroke = paint(e.searchAttributeByName("strokeColor"), alpha * number(e, "strokeAlpha", 1));
        float width = number(e, "strokeWidth", 0);
        if (stroke != null && width > 0) {
            int cap = switch ((int) number(e, "strokeLineCap", 0)) {
                case 1 -> BasicStroke.CAP_ROUND;
                case 2 -> BasicStroke.CAP_SQUARE;
                default -> BasicStroke.CAP_BUTT;
            };
            int join = switch ((int) number(e, "strokeLineJoin", 0)) {
                case 1 -> BasicStroke.JOIN_ROUND;
                case 2 -> BasicStroke.JOIN_BEVEL;
                default -> BasicStroke.JOIN_MITER;
            };
            g.setPaint(stroke);
            g.setStroke(new BasicStroke(width, cap, join, Math.max(1, number(e, "strokeMiterLimit", 4))));
            g.draw(shape);
        }
    }

    private Paint paint(ResXmlAttribute attr, float alpha) {
        if (attr == null) return null;
        Object value = paints.apply(attr);
        if (value instanceof Color c) return withAlpha(c, alpha);
        if (value instanceof ResXmlElement gradient) return gradient(gradient, alpha);
        return null;
    }

    private Paint gradient(ResXmlElement e, float alpha) {
        List<Float> offsets = new ArrayList<>();
        List<Color> colors = new ArrayList<>();
        for (ResXmlElement item : (Iterable<ResXmlElement>) e::getElements) {
            if (!"item".equals(item.getName())) continue;
            Object c = paints.apply(item.searchAttributeByName("color"));
            if (!(c instanceof Color color)) continue;
            offsets.add(number(item, "offset", offsets.isEmpty() ? 0 : 1));
            colors.add(withAlpha(color, alpha));
        }
        if (colors.isEmpty()) {
            for (String name : new String[] {"startColor", "centerColor", "endColor"}) {
                if (paints.apply(e.searchAttributeByName(name)) instanceof Color color) colors.add(withAlpha(color, alpha));
            }
            for (int i = 0; i < colors.size(); i++) offsets.add(colors.size() == 1 ? 0 : i / (float) (colors.size() - 1));
        }
        if (colors.isEmpty()) return null;
        if (colors.size() == 1) return colors.get(0);
        // Java wants strictly increasing fractions.
        float[] fractions = new float[offsets.size()];
        float last = -1;
        for (int i = 0; i < fractions.length; i++) {
            float f = Math.max(0, Math.min(1, offsets.get(i)));
            fractions[i] = last = Math.max(f, Math.min(1, last + 1e-4f));
        }
        Color[] cs = colors.toArray(Color[]::new);
        MultipleGradientPaint.CycleMethod cycle = switch ((int) number(e, "tileMode", 0)) {
            case 2 -> MultipleGradientPaint.CycleMethod.REPEAT;
            case 3 -> MultipleGradientPaint.CycleMethod.REFLECT;
            default -> MultipleGradientPaint.CycleMethod.NO_CYCLE;
        };
        try {
            if ((int) number(e, "type", 0) == 1) {
                float r = number(e, "gradientRadius", 0);
                if (r <= 0) return cs[cs.length - 1];
                return new RadialGradientPaint(new Point2D.Float(number(e, "centerX", 0), number(e, "centerY", 0)),
                        r, fractions, cs, cycle);
            }
            // Linear; a sweep gradient is drawn as linear (close enough for an icon).
            Point2D start = new Point2D.Float(number(e, "startX", 0), number(e, "startY", 0));
            Point2D end = new Point2D.Float(number(e, "endX", 0), number(e, "endY", 0));
            if (start.equals(end)) return cs[cs.length - 1];
            return new LinearGradientPaint(start, end, fractions, cs, cycle);
        } catch (IllegalArgumentException ex) {
            return cs[0];
        }
    }

    private static Color withAlpha(Color c, float alpha) {
        if (alpha >= 1) return c;
        return new Color(c.getRed(), c.getGreen(), c.getBlue(), Math.round(c.getAlpha() * Math.max(0, alpha)));
    }

    private static String text(ResXmlElement e, String name) {
        ResXmlAttribute a = e.searchAttributeByName(name);
        return a == null ? null : a.getValueString();
    }

    /** A numeric attribute (float or integer), or {@code fallback}. */
    static float number(ResXmlElement e, String name, float fallback) {
        ResXmlAttribute a = e.searchAttributeByName(name);
        if (a == null) return fallback;
        DataType type = a.getDataType();
        if (type == DataType.FLOAT) return Float.intBitsToFloat(a.getData());
        if (type == DataType.DEC || type == DataType.HEX || type == DataType.BOOLEAN) return a.getData();
        if (type == DataType.DIMENSION) return complexValue(a.getData());
        if (type == DataType.FRACTION) return complexValue(a.getData());
        if (type == DataType.STRING) {
            try {
                return Float.parseFloat(a.getValueString());
            } catch (RuntimeException ex) {
                return fallback;
            }
        }
        return fallback;
    }

    /** The number in a complex (dimension/fraction) value, without its unit. */
    private static float complexValue(int data) {
        float[] radix = {1f / (1 << 8), 1f / (1 << 15), 1f / (1 << 23), 1f / (1L << 31)};
        return (data & 0xffffff00) * radix[(data >> 4) & 3];
    }

    // ---- path data ----

    /** Parses SVG/Android path data. {@code fillType} 1 is even-odd. */
    static Path2D.Float path(String data, int fillType) {
        Path2D.Float p = new Path2D.Float(fillType == 1 ? Path2D.WIND_EVEN_ODD : Path2D.WIND_NON_ZERO);
        Scanner s = new Scanner(data);
        float x = 0, y = 0, startX = 0, startY = 0, ctrlX = 0, ctrlY = 0;
        char cmd = 0, prev = 0;
        while (s.more()) {
            if (s.atCommand()) cmd = s.command();
            else if (cmd == 0) throw new IllegalArgumentException("path data must start with a command");
            boolean rel = Character.isLowerCase(cmd);
            float ox = rel ? x : 0, oy = rel ? y : 0;
            switch (Character.toUpperCase(cmd)) {
                case 'M' -> {
                    x = ox + s.number();
                    y = oy + s.number();
                    p.moveTo(x, y);
                    startX = x;
                    startY = y;
                    // Further pairs are line-tos.
                    cmd = rel ? 'l' : 'L';
                }
                case 'L' -> {
                    x = ox + s.number();
                    y = oy + s.number();
                    p.lineTo(x, y);
                }
                case 'H' -> {
                    x = ox + s.number();
                    p.lineTo(x, y);
                }
                case 'V' -> {
                    y = oy + s.number();
                    p.lineTo(x, y);
                }
                case 'C' -> {
                    float x1 = ox + s.number(), y1 = oy + s.number();
                    ctrlX = ox + s.number();
                    ctrlY = oy + s.number();
                    x = ox + s.number();
                    y = oy + s.number();
                    p.curveTo(x1, y1, ctrlX, ctrlY, x, y);
                }
                case 'S' -> {
                    boolean after = "CcSs".indexOf(prev) >= 0;
                    float x1 = after ? 2 * x - ctrlX : x, y1 = after ? 2 * y - ctrlY : y;
                    ctrlX = ox + s.number();
                    ctrlY = oy + s.number();
                    x = ox + s.number();
                    y = oy + s.number();
                    p.curveTo(x1, y1, ctrlX, ctrlY, x, y);
                }
                case 'Q' -> {
                    ctrlX = ox + s.number();
                    ctrlY = oy + s.number();
                    x = ox + s.number();
                    y = oy + s.number();
                    p.quadTo(ctrlX, ctrlY, x, y);
                }
                case 'T' -> {
                    boolean after = "QqTt".indexOf(prev) >= 0;
                    ctrlX = after ? 2 * x - ctrlX : x;
                    ctrlY = after ? 2 * y - ctrlY : y;
                    x = ox + s.number();
                    y = oy + s.number();
                    p.quadTo(ctrlX, ctrlY, x, y);
                }
                case 'A' -> {
                    float rx = s.number(), ry = s.number(), angle = s.number();
                    boolean large = s.flag(), sweep = s.flag();
                    float ex = ox + s.number(), ey = oy + s.number();
                    arc(p, x, y, ex, ey, rx, ry, angle, large, sweep);
                    x = ex;
                    y = ey;
                }
                case 'Z' -> {
                    p.closePath();
                    x = startX;
                    y = startY;
                }
                default -> throw new IllegalArgumentException("unknown path command " + cmd);
            }
            prev = cmd;
        }
        return p;
    }

    /** An SVG elliptical arc, as cubic curves. */
    private static void arc(Path2D p, double x0, double y0, double x, double y, double rx, double ry,
                            double angle, boolean large, boolean sweep) {
        if (x0 == x && y0 == y) return;
        rx = Math.abs(rx);
        ry = Math.abs(ry);
        if (rx == 0 || ry == 0) {
            p.lineTo(x, y);
            return;
        }
        double phi = Math.toRadians(angle % 360), cos = Math.cos(phi), sin = Math.sin(phi);
        double dx = (x0 - x) / 2, dy = (y0 - y) / 2;
        double x1 = cos * dx + sin * dy, y1 = -sin * dx + cos * dy;
        double lambda = (x1 * x1) / (rx * rx) + (y1 * y1) / (ry * ry);
        if (lambda > 1) {
            rx *= Math.sqrt(lambda);
            ry *= Math.sqrt(lambda);
        }
        double num = rx * rx * ry * ry - rx * rx * y1 * y1 - ry * ry * x1 * x1;
        double den = rx * rx * y1 * y1 + ry * ry * x1 * x1;
        double coef = (large == sweep ? -1 : 1) * Math.sqrt(Math.max(0, num / den));
        double cx1 = coef * rx * y1 / ry, cy1 = -coef * ry * x1 / rx;
        double cx = cos * cx1 - sin * cy1 + (x0 + x) / 2, cy = sin * cx1 + cos * cy1 + (y0 + y) / 2;
        double theta = Math.atan2((y1 - cy1) / ry, (x1 - cx1) / rx);
        double delta = Math.atan2((-y1 - cy1) / ry, (-x1 - cx1) / rx) - theta;
        if (sweep && delta < 0) delta += 2 * Math.PI;
        else if (!sweep && delta > 0) delta -= 2 * Math.PI;
        int segments = (int) Math.ceil(Math.abs(delta) / (Math.PI / 2));
        double step = delta / segments, t = 4.0 / 3 * Math.tan(step / 4);
        for (int i = 0; i < segments; i++) {
            double a1 = theta + i * step, a2 = a1 + step;
            double c1 = Math.cos(a1), s1 = Math.sin(a1), c2 = Math.cos(a2), s2 = Math.sin(a2);
            double[] pts = {c1 - t * s1, s1 + t * c1, c2 + t * s2, s2 - t * c2, c2, s2};
            double[] out = new double[6];
            for (int j = 0; j < 6; j += 2) {
                double ux = pts[j] * rx, uy = pts[j + 1] * ry;
                out[j] = cos * ux - sin * uy + cx;
                out[j + 1] = sin * ux + cos * uy + cy;
            }
            p.curveTo(out[0], out[1], out[2], out[3], out[4], out[5]);
        }
    }

    /** Reads commands, numbers and arc flags from path data. */
    private static final class Scanner {
        private final String s;
        private int i;

        Scanner(String s) {
            this.s = s;
        }

        private void skip() {
            while (i < s.length() && (Character.isWhitespace(s.charAt(i)) || s.charAt(i) == ',')) i++;
        }

        boolean more() {
            skip();
            return i < s.length();
        }

        boolean atCommand() {
            skip();
            char c = s.charAt(i);
            return Character.isLetter(c) && c != 'e' && c != 'E';
        }

        char command() {
            return s.charAt(i++);
        }

        boolean flag() {
            skip();
            char c = s.charAt(i++);
            if (c != '0' && c != '1') throw new IllegalArgumentException("bad arc flag in path data");
            return c == '1';
        }

        float number() {
            skip();
            int start = i;
            if (i < s.length() && (s.charAt(i) == '-' || s.charAt(i) == '+')) i++;
            boolean dot = false, digits = false;
            while (i < s.length()) {
                char c = s.charAt(i);
                if (Character.isDigit(c)) digits = true;
                else if (c == '.' && !dot) dot = true;
                else break;
                i++;
            }
            if (digits && i < s.length() && (s.charAt(i) == 'e' || s.charAt(i) == 'E')) {
                i++;
                if (i < s.length() && (s.charAt(i) == '-' || s.charAt(i) == '+')) i++;
                while (i < s.length() && Character.isDigit(s.charAt(i))) i++;
            }
            if (!digits) throw new IllegalArgumentException("expected a number in path data at " + start);
            return Float.parseFloat(s.substring(start, i));
        }
    }
}
