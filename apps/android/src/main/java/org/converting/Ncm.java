package org.converting;

import android.util.Base64;

import java.io.File;
import java.io.IOException;
import java.io.InputStream;
import java.io.OutputStream;
import java.io.RandomAccessFile;
import java.nio.charset.StandardCharsets;
import java.util.ArrayList;
import java.util.Arrays;
import java.util.List;

import javax.crypto.Cipher;
import javax.crypto.spec.SecretKeySpec;

/**
 * 网易云音乐 {@code .ncm} 容器的解密实现，算法与桌面端
 * {@code crates/converters/audio/src/ncm.rs} 一致（移植自 ncm2mp3-go，MIT）。
 * AES-128-ECB 使用平台自带的 javax.crypto，音频数据只做按字节异或还原，保证无损。
 */
final class Ncm {
    private static final byte[] CORE_KEY = {0x68, 0x7A, 0x48, 0x52, 0x41, 0x6D, 0x73, 0x6F,
            0x35, 0x6B, 0x49, 0x6E, 0x62, 0x61, 0x78, 0x57};
    private static final byte[] META_KEY = {0x23, 0x31, 0x34, 0x6C, 0x6A, 0x6B, 0x5F, 0x21,
            0x5C, 0x5D, 0x26, 0x30, 0x55, 0x3C, 0x27, 0x28};
    private static final byte[] MAGIC = {'C', 'T', 'E', 'N', 'F', 'D', 'A', 'M'};
    private static final int KEY_XOR = 0x64;
    private static final int META_XOR = 0x63;
    private static final int KEY_PREFIX_LEN = 17; // "neteasecloudmusic"
    private static final int META_PREFIX_LEN = 6; // "music:"
    private static final int META_TAG_LEN = 22; // "163 key(Don't modify):"
    private static final int PROBE_SIZE = 288 * 1024;
    private static final long MAX_COVER_SIZE = 32L << 20;
    private static final int CHUNK = 64 * 1024;

    private Ncm() {
    }

    /** NCM 探测结果：标签、容器、音频数据起点、KeyBox 与封面位置。 */
    static final class Opened {
        final String title, artist, album;
        final String muxer, extension, mime;
        final long audioStart;
        final int[] keyBox;
        final long coverStart, coverLength;

        Opened(String title, String artist, String album, String muxer, String extension,
               String mime, long audioStart, int[] keyBox, long coverStart, long coverLength) {
            this.title = title;
            this.artist = artist;
            this.album = album;
            this.muxer = muxer;
            this.extension = extension;
            this.mime = mime;
            this.audioStart = audioStart;
            this.keyBox = keyBox;
            this.coverStart = coverStart;
            this.coverLength = coverLength;
        }
    }

    /** 文件头是否为 CTENFDAM。 */
    static boolean isNcm(File file) {
        try (InputStream in = new java.io.FileInputStream(file)) {
            return isNcm(in);
        } catch (IOException e) {
            return false;
        }
    }

    static boolean isNcm(InputStream in) throws IOException {
        byte[] head = new byte[8];
        int read = 0;
        while (read < head.length) {
            int n = in.read(head, read, head.length - read);
            if (n < 0) break;
            read += n;
        }
        return read == head.length && Arrays.equals(head, MAGIC);
    }

    /**
     * 只解析文件头并解密探测窗口以识别内部音频格式，不解密完整音频。
     * 输入只需包含头部与音频开头（探测用临时文件可以只复制前若干 MB）。
     */
    static Opened open(File file) throws IOException {
        try (RandomAccessFile raf = new RandomAccessFile(file, "r")) {
            Header header = parseHeader(raf);
            int[] mask = xorMask(header.keyBox);
            // 少数文件封面后带对齐填充，两种音频起点都试一次。
            List<Long> starts = new ArrayList<>();
            if (header.extra > 0 && header.extra < (1L << 20)) {
                starts.add(header.audioStart + header.extra);
            }
            starts.add(header.audioStart);
            for (long start : starts) {
                raf.seek(start);
                byte[] head = new byte[PROBE_SIZE];
                int n = readFull(raf, head);
                decryptInPlace(head, 0, n, mask);
                String format = sniffFormat(head, n);
                if (format != null) {
                    String[] container = containerOf(format);
                    return new Opened(header.title, header.artist, header.album,
                            container[1], container[0], container[2],
                            start, header.keyBox, header.coverStart, header.coverLength);
                }
            }
            throw new IOException("解密后的数据不是可识别的音频");
        }
    }

    /** 解密 NCM 音频流并写入 dest。cancelled 返回 true 时中止。 */
    static void decryptTo(File file, Opened opened, File dest, BooleanSupplier cancelled)
            throws IOException {
        try (RandomAccessFile in = new RandomAccessFile(file, "r");
             OutputStream out = new java.io.FileOutputStream(dest)) {
            in.seek(opened.audioStart);
            int[] mask = xorMask(opened.keyBox);
            byte[] buffer = new byte[CHUNK];
            long offset = 0;
            while (true) {
                if (cancelled.getAsBoolean()) throw new IOException("cancelled");
                int n = in.read(buffer);
                if (n <= 0) return;
                decryptInPlace(buffer, (int) (offset & 0xFF), n, mask);
                out.write(buffer, 0, n);
                offset += n;
            }
        }
    }

    /** 读取封面原始字节，按魔数确定扩展名（jpg / png）；无封面或格式未知返回 null。 */
    static byte[] cover(File file, Opened opened, String[] mimeOut) throws IOException {
        if (opened.coverLength <= 0) return null;
        try (RandomAccessFile raf = new RandomAccessFile(file, "r")) {
            raf.seek(opened.coverStart);
            byte[] cover = new byte[(int) opened.coverLength];
            if (readFull(raf, cover) < cover.length) return null;
            if (cover.length >= 2 && (cover[0] & 0xFF) == 0xFF && (cover[1] & 0xFF) == 0xD8) {
                mimeOut[0] = "jpg";
                return cover;
            }
            if (cover.length >= 2 && (cover[0] & 0xFF) == 0x89 && cover[1] == 0x50) {
                mimeOut[0] = "png";
                return cover;
            }
            return null;
        }
    }

    // ------------------------------------------------------------------
    // 头部解析
    // ------------------------------------------------------------------

    private static final class Header {
        String title = "", artist = "", album = "";
        int[] keyBox;
        long audioStart, extra, coverStart, coverLength;
    }

    private static Header parseHeader(RandomAccessFile raf) throws IOException {
        byte[] head = new byte[10];
        raf.readFully(head);
        if (!Arrays.equals(Arrays.copyOf(head, 8), MAGIC)) {
            throw new IOException("文件头不是 CTENFDAM");
        }

        int keyLength = readU32(raf);
        byte[] keyBlob = new byte[keyLength];
        raf.readFully(keyBlob);
        for (int i = 0; i < keyBlob.length; i++) {
            keyBlob[i] ^= KEY_XOR;
        }
        byte[] keyPlain = aesEcbDecrypt(keyBlob, CORE_KEY);
        if (keyPlain.length < KEY_PREFIX_LEN) throw new IOException("音频密钥太短");
        keyPlain = pkcs7Strip(Arrays.copyOfRange(keyPlain, KEY_PREFIX_LEN, keyPlain.length));
        if (keyPlain.length > 128) {
            keyPlain = Arrays.copyOf(keyPlain, 128); // 音频密钥最长 128 字节
        }

        int metaLength = readU32(raf);
        String[] info = {"", "", ""};
        if (metaLength > 0) {
            byte[] metaBlob = new byte[metaLength];
            raf.readFully(metaBlob);
            for (int i = 0; i < metaBlob.length; i++) {
                metaBlob[i] ^= META_XOR;
            }
            info = decodeMeta(metaBlob);
        }

        raf.skipBytes(5); // 元数据后是 5 字节保留区
        long coverFrameLength = readU32(raf) & 0xFFFFFFFFL;
        long imageLength = readU32(raf) & 0xFFFFFFFFL;
        long coverStart = raf.getFilePointer();
        if (imageLength > MAX_COVER_SIZE) throw new IOException("封面过大");

        Header header = new Header();
        header.title = info[0];
        header.artist = info[1];
        header.album = info[2];
        header.keyBox = buildKeyBox(keyPlain);
        header.coverStart = coverStart;
        header.coverLength = imageLength;
        header.audioStart = coverStart + imageLength;
        header.extra = Math.max(0, coverFrameLength - imageLength);
        return header;
    }

    private static int readU32(RandomAccessFile raf) throws IOException {
        byte[] b = new byte[4];
        raf.readFully(b);
        return (b[0] & 0xFF) | (b[1] & 0xFF) << 8 | (b[2] & 0xFF) << 16 | (b[3] & 0xFF) << 24;
    }

    /** `(扩展名, muxer, mime)`，NCM 内部实际音频格式到容器的映射。 */
    private static String[] containerOf(String format) {
        switch (format) {
            case "flac": return new String[]{"flac", "flac", "audio/flac"};
            case "ogg": return new String[]{"ogg", "ogg", "audio/ogg"};
            case "m4a": return new String[]{"m4a", "ipod", "audio/mp4"};
            case "wav": return new String[]{"wav", "wav", "audio/wav"};
            // MP3 是最常见格式，未知时也按 MP3 兜底。
            default: return new String[]{"mp3", "mp3", "audio/mpeg"};
        }
    }

    private static byte[] pkcs7Strip(byte[] data) {
        if (data.length == 0) return data;
        int padding = data[data.length - 1] & 0xFF;
        if (padding < 1 || padding > 16 || padding > data.length) return data;
        for (int i = data.length - padding; i < data.length; i++) {
            if (data[i] != padding) return data;
        }
        return Arrays.copyOf(data, data.length - padding);
    }

    // ------------------------------------------------------------------
    // 音频格式嗅探
    // ------------------------------------------------------------------

    private static int stripId3v2(byte[] data, int length) {
        int offset = 0;
        while (length - offset >= 10 && data[offset] == 'I' && data[offset + 1] == 'D'
                && data[offset + 2] == '3') {
            int size = (data[offset + 6] & 0x7F) << 21 | (data[offset + 7] & 0x7F) << 14
                    | (data[offset + 8] & 0x7F) << 7 | (data[offset + 9] & 0x7F);
            int total = 10 + size;
            if (data[offset + 3] == 4 && (data[offset + 5] & 0x10) != 0) total += 10; // v2.4 footer
            if (total < 10 || total > length - offset) break;
            offset += total;
        }
        return offset;
    }

    private static int indexOf(byte[] data, int from, int to, byte[] mark) {
        for (int i = from; i + mark.length <= to; i++) {
            boolean hit = true;
            for (int j = 0; j < mark.length; j++) {
                if (data[i + j] != mark[j]) {
                    hit = false;
                    break;
                }
            }
            if (hit) return i;
        }
        return -1;
    }

    private static String sniffFormat(byte[] data, int length) {
        int offset = stripId3v2(data, length);
        int rest = length - offset;
        if (rest >= 4) {
            if (data[offset] == 'f' && data[offset + 1] == 'L' && data[offset + 2] == 'a'
                    && data[offset + 3] == 'C') return "flac";
            if (data[offset] == 'O' && data[offset + 1] == 'g' && data[offset + 2] == 'g'
                    && data[offset + 3] == 'S') return "ogg";
            if (data[offset] == 'R' && data[offset + 1] == 'I' && data[offset + 2] == 'F'
                    && data[offset + 3] == 'F') return "wav";
            if (rest >= 8 && data[offset + 4] == 'f' && data[offset + 5] == 't'
                    && data[offset + 6] == 'y' && data[offset + 7] == 'p') return "m4a";
        }
        if (length >= 3 && data[0] == 'I' && data[1] == 'D' && data[2] == '3') return "mp3";
        if (rest >= 2 && (data[offset] & 0xFF) == 0xFF && (data[offset + 1] & 0xE0) == 0xE0) {
            return "mp3";
        }
        // 少数文件前面有脏字节，在探测窗口内再找明显的容器标记。
        int window = Math.min(rest, 256 * 1024);
        byte[][] marks = {{'f', 'L', 'a', 'C'}, {'O', 'g', 'g', 'S'}, {'I', 'D', '3'}};
        String[] exts = {"flac", "ogg", "mp3"};
        for (int i = 0; i < marks.length; i++) {
            if (indexOf(data, offset, offset + window, marks[i]) >= 0) return exts[i];
        }
        return null;
    }

    // ------------------------------------------------------------------
    // KeyBox 与异或解密
    // ------------------------------------------------------------------

    private static int[] buildKeyBox(byte[] key) {
        int[] box = new int[256];
        for (int i = 0; i < 256; i++) box[i] = i;
        int last = 0;
        int off = 0;
        for (int i = 0; i < 256; i++) {
            int swap = box[i];
            int c = (swap + last + (key[off] & 0xFF)) & 0xFF;
            off = (off + 1) % key.length;
            box[i] = box[c];
            box[c] = swap;
            last = c;
        }
        return box;
    }

    private static int[] xorMask(int[] keyBox) {
        int[] table = new int[256];
        for (int k = 0; k < 256; k++) {
            int j = (k + 1) & 0xFF;
            int j2 = (keyBox[j] + j) & 0xFF;
            table[k] = keyBox[(keyBox[j] + keyBox[j2]) & 0xFF];
        }
        return table;
    }

    private static void decryptInPlace(byte[] data, int offsetMod, int length, int[] mask) {
        int offset = offsetMod & 0xFF;
        for (int i = 0; i < length; i++) {
            data[i] ^= (byte) mask[(offset + i) & 0xFF];
        }
    }

    private static int readFull(RandomAccessFile raf, byte[] buffer) throws IOException {
        int n = 0;
        while (n < buffer.length) {
            int read = raf.read(buffer, n, buffer.length - n);
            if (read < 0) break;
            n += read;
        }
        return n;
    }

    // ------------------------------------------------------------------
    // 元数据
    // ------------------------------------------------------------------

    /** 返回 {title, artist, album}，解析失败时返回空串。 */
    private static String[] decodeMeta(byte[] blob) {
        try {
            if (blob.length <= META_TAG_LEN) return new String[]{"", "", ""};
            String body = new String(Arrays.copyOfRange(blob, META_TAG_LEN, blob.length),
                    StandardCharsets.UTF_8).trim();
            byte[] decoded = Base64.decode(padBase64(body), Base64.NO_WRAP);
            byte[] plain = aesEcbDecrypt(decoded, META_KEY);
            if (plain.length <= META_PREFIX_LEN) return new String[]{"", "", ""};
            String json = new String(Arrays.copyOfRange(plain, META_PREFIX_LEN, plain.length),
                    StandardCharsets.UTF_8);
            int start = json.indexOf('{');
            if (start < 0) return new String[]{"", "", ""};
            org.json.JSONObject obj = new org.json.JSONObject(json.substring(start));
            String title = obj.optString("musicName", "").trim();
            String album = obj.optString("album", "").trim();
            List<String> artists = new ArrayList<>();
            Object artistValue = obj.opt("artist");
            if (artistValue instanceof org.json.JSONArray) {
                org.json.JSONArray array = (org.json.JSONArray) artistValue;
                for (int i = 0; i < array.length(); i++) {
                    Object item = array.opt(i);
                    if (item instanceof String) {
                        addArtist(artists, (String) item);
                    } else if (item instanceof org.json.JSONArray
                            && ((org.json.JSONArray) item).length() > 0) {
                        addArtist(artists, ((org.json.JSONArray) item).optString(0, ""));
                    }
                }
            } else if (artistValue instanceof String) {
                addArtist(artists, (String) artistValue);
            }
            return new String[]{title, String.join("/", artists), album};
        } catch (Exception e) {
            return new String[]{"", "", ""};
        }
    }

    private static void addArtist(List<String> artists, String name) {
        String trimmed = name == null ? "" : name.trim();
        if (!trimmed.isEmpty()) artists.add(trimmed);
    }

    private static String padBase64(String body) {
        StringBuilder padded = new StringBuilder(body);
        while (padded.length() % 4 != 0) padded.append('=');
        return padded.toString();
    }

    private static byte[] aesEcbDecrypt(byte[] data, byte[] key) throws IOException {
        try {
            Cipher cipher = Cipher.getInstance("AES/ECB/NoPadding");
            cipher.init(Cipher.DECRYPT_MODE, new SecretKeySpec(key, "AES"));
            return cipher.doFinal(data);
        } catch (Exception e) {
            throw new IOException("AES 解密失败", e);
        }
    }

    /** MediaJob 转换取消时用的极简回调。 */
    interface BooleanSupplier {
        boolean getAsBoolean();
    }
}
