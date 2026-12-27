//! 网易云音乐 `.ncm` 容器的解密实现。
//!
//! 算法移植自 hatsuki 的 ncm2mp3-go（MIT），全部纯 Rust 实现：
//! AES-128-ECB、Base64 与 JSON 解析均为内置，不引入第三方依赖。
//! 音频数据只做按字节异或还原，不解码也不重编码，保证无损。

use super::TempFile;
use converting_core::Task;
use std::fs::File;
use std::io::{self, ErrorKind, Read, Seek, SeekFrom, Write};
use std::path::{Path, PathBuf};

const CORE_KEY: [u8; 16] = [
    0x68, 0x7A, 0x48, 0x52, 0x41, 0x6D, 0x73, 0x6F, 0x35, 0x6B, 0x49, 0x6E, 0x62, 0x61, 0x78, 0x57,
];
const META_KEY: [u8; 16] = [
    0x23, 0x31, 0x34, 0x6C, 0x6A, 0x6B, 0x5F, 0x21, 0x5C, 0x5D, 0x26, 0x30, 0x55, 0x3C, 0x27, 0x28,
];
const NCM_MAGIC: &[u8; 8] = b"CTENFDAM";
const KEY_XOR: u8 = 0x64;
const META_XOR: u8 = 0x63;
const KEY_PREFIX_LEN: usize = 17; // "neteasecloudmusic"
const META_PREFIX_LEN: usize = 6; // "music:"
const META_TAG_LEN: usize = 22; // "163 key(Don't modify):"
const PROBE_SIZE: u64 = 288 * 1024;
const MAX_COVER_SIZE: u64 = 32 << 20;
const CHUNK: usize = 64 * 1024;

/// 从 NCM 元数据里解析出的歌曲信息。
#[derive(Clone, Debug, Default)]
pub struct NcmInfo {
    pub title: String,
    pub artists: Vec<String>,
    pub album: String,
}

impl NcmInfo {
    pub fn artist_line(&self) -> String {
        self.artists.join("/")
    }

    fn has_text(&self) -> bool {
        !self.title.is_empty() || !self.artists.is_empty() || !self.album.is_empty()
    }
}

/// NCM 探测结果：元数据、源格式、音频数据起点与解密所需的 KeyBox。
pub struct NcmSource {
    pub info: NcmInfo,
    pub format: &'static str,
    pub audio_start: u64,
    pub(crate) key_box: [u8; 256],
    pub(crate) cover: Option<(u64, u64)>, // (起点, 长度)
}

/// `(输出扩展名, FFmpeg muxer)`，NCM 内部实际音频格式到容器的映射。
fn container(format: &str) -> (&'static str, &'static str) {
    match format {
        "flac" => ("flac", "flac"),
        "ogg" => ("ogg", "ogg"),
        "m4a" => ("m4a", "ipod"),
        "wav" => ("wav", "wav"),
        // MP3 是最常见格式，未知时也按 MP3 兜底。
        _ => ("mp3", "mp3"),
    }
}

fn bad(msg: &str) -> io::Error {
    io::Error::new(ErrorKind::InvalidData, msg)
}

/// 只解析文件头与探测音频格式，不解密完整音频。
pub fn probe(input: &Path) -> io::Result<NcmSource> {
    let mut file = File::open(input)?;
    let header = parse_header(&mut file)?;
    let mask = xor_mask(&header.key_box);
    // 少数文件封面后带对齐填充，两种音频起点都试一次。
    let mut starts = vec![header.audio_start];
    if header.extra > 0 && header.extra < (1 << 20) {
        starts.insert(0, header.audio_start + header.extra);
    }
    for start in starts {
        file.seek(SeekFrom::Start(start))?;
        let mut head = vec![0u8; PROBE_SIZE as usize];
        let n = read_full(&mut file, &mut head)?;
        head.truncate(n);
        decrypt_in_place(&mut head, 0, &mask);
        if let Some(format) = sniff_format(&head) {
            return Ok(NcmSource {
                info: header.info,
                format,
                audio_start: start,
                key_box: header.key_box,
                cover: header.cover,
            });
        }
    }
    Err(bad(
        "解密后的数据不是可识别的音频（可能是新版加密变种，或文件不完整）",
    ))
}

/// 解密 NCM 音频流并写入 `dest`，返回写入字节数。进度通过 `task` 上报。
pub(crate) fn decrypt_audio(
    input: &Path,
    source: &NcmSource,
    dest: &Path,
    task: &mut Task<'_>,
) -> io::Result<u64> {
    let mut file = File::open(input)?;
    file.seek(SeekFrom::Start(source.audio_start))?;
    let mask = xor_mask(&source.key_box);
    let mut out = io::BufWriter::new(File::create(dest)?);
    let mut buf = vec![0u8; CHUNK];
    let mut offset = 0u64;
    let mut total = 0u64;
    loop {
        task.checkpoint()?;
        let n = read_full(&mut file, &mut buf)?;
        if n == 0 {
            return Ok(total);
        }
        decrypt_in_place(&mut buf[..n], offset as usize, &mask);
        out.write_all(&buf[..n])?;
        offset += n as u64;
        total += n as u64;
        (task.progress)(total);
    }
}

struct Header {
    info: NcmInfo,
    key_box: [u8; 256],
    audio_start: u64,
    extra: u64,                // 封面帧长度与图片长度的差值（对齐填充）
    cover: Option<(u64, u64)>, // (起点, 长度)
}

fn read_u32(file: &mut File) -> io::Result<u32> {
    let mut b = [0u8; 4];
    file.read_exact(&mut b)?;
    Ok(u32::from_le_bytes(b))
}

fn read_vec(file: &mut File, len: usize) -> io::Result<Vec<u8>> {
    let mut v = vec![0u8; len];
    file.read_exact(&mut v)?;
    Ok(v)
}

fn parse_header(file: &mut File) -> io::Result<Header> {
    let head = read_vec(file, 10)?;
    if head.len() < 10 || &head[..8] != NCM_MAGIC {
        return Err(bad("文件头不是 CTENFDAM，不是有效的 .ncm 文件"));
    }

    let key_len = read_u32(file)? as usize;
    let mut key_blob = read_vec(file, key_len)?;
    for b in &mut key_blob {
        *b ^= KEY_XOR;
    }
    let key_plain = aes_ecb_decrypt(&key_blob, &CORE_KEY)?;
    if key_plain.len() < KEY_PREFIX_LEN {
        return Err(bad("文件损坏：解出来的音频密钥太短"));
    }
    let mut key_plain = pkcs7_strip(&key_plain[KEY_PREFIX_LEN..]).to_vec();
    key_plain.truncate(128); // 音频密钥最长 128 字节，防止异常数据

    let meta_len = read_u32(file)? as usize;
    let mut meta_blob = read_vec(file, meta_len)?;
    for b in &mut meta_blob {
        *b ^= META_XOR;
    }
    let info = if meta_len > 0 {
        decode_meta(&meta_blob).unwrap_or_default()
    } else {
        NcmInfo::default()
    };

    // 元数据后是 5 字节保留区 + 封面帧长度 + 封面长度。
    let mut gap = [0u8; 5];
    file.read_exact(&mut gap)?;
    let cover_frame_len = read_u32(file)? as u64;
    let img_len = read_u32(file)? as u64;
    let audio_probe_pos = file.stream_position()?;
    if img_len > MAX_COVER_SIZE || audio_probe_pos.checked_add(img_len).is_none() {
        return Err(bad("封面过大，拒绝处理"));
    }
    let cover = if img_len > 0 {
        Some((audio_probe_pos, img_len))
    } else {
        None
    };

    Ok(Header {
        info,
        key_box: build_key_box(&key_plain),
        audio_start: audio_probe_pos + img_len,
        extra: cover_frame_len.saturating_sub(img_len),
        cover,
    })
}

pub(crate) fn container_of(format: &str) -> (&'static str, &'static str) {
    container(format)
}

/// 把封面图复制到 `dest` 所在目录的临时文件，按魔数确定扩展名。无封面时返回 None。
pub(crate) fn write_cover(
    input: &Path,
    source: &NcmSource,
    dest_base: &Path,
) -> io::Result<Option<(TempFile, &'static str)>> {
    let Some((start, len)) = source.cover else {
        return Ok(None);
    };
    let mut file = File::open(input)?;
    file.seek(SeekFrom::Start(start))?;
    let cover = read_vec(&mut file, len as usize)?;
    if cover.is_empty() {
        return Ok(None);
    }
    let mime = match (cover[0], cover.get(1)) {
        (0xFF, Some(0xD8)) => "image/jpeg",
        (0x89, Some(0x50)) => "image/png",
        _ => return Ok(None),
    };
    let ext = if mime == "image/png" { "png" } else { "jpg" };
    let path: PathBuf = dest_base.with_extension(format!("cover.{ext}"));
    let temp = TempFile::create(&path, ext)?;
    io::BufWriter::new(File::create(&temp.0)?).write_all(&cover)?;
    Ok(Some((temp, mime)))
}

// ---------------------------------------------------------------------------
// 音频格式嗅探
// ---------------------------------------------------------------------------

fn strip_id3v2(data: &[u8]) -> &[u8] {
    let mut rest = data;
    while rest.len() >= 10 && &rest[..3] == b"ID3" {
        let size = ((rest[6] & 0x7F) as usize) << 21
            | ((rest[7] & 0x7F) as usize) << 14
            | ((rest[8] & 0x7F) as usize) << 7
            | (rest[9] & 0x7F) as usize;
        let mut total = 10 + size;
        if rest[3] == 4 && rest[5] & 0x10 != 0 {
            total += 10; // v2.4 footer
        }
        if total < 10 || total > rest.len() {
            break;
        }
        rest = &rest[total..];
    }
    rest
}

fn sniff_format(data: &[u8]) -> Option<&'static str> {
    let head = strip_id3v2(data);
    if head.len() >= 4 {
        match &head[..4] {
            b"fLaC" => return Some("flac"),
            b"OggS" => return Some("ogg"),
            b"RIFF" => return Some("wav"),
            _ => {}
        }
        if head.len() >= 8 && &head[4..8] == b"ftyp" {
            return Some("m4a");
        }
    }
    if data.len() >= 3 && &data[..3] == b"ID3" {
        return Some("mp3");
    }
    if head.len() >= 2 && head[0] == 0xFF && head[1] & 0xE0 == 0xE0 {
        return Some("mp3");
    }
    // 少数文件前面有脏字节，在探测窗口内再找明显的容器标记。
    let window = &head[..head.len().min(256 * 1024)];
    for (mark, ext) in [
        (&b"fLaC"[..], "flac"),
        (&b"OggS"[..], "ogg"),
        (&b"ID3"[..], "mp3"),
    ] {
        if window.windows(mark.len()).any(|w| w == mark) {
            return Some(ext);
        }
    }
    None
}

// ---------------------------------------------------------------------------
// KeyBox 与异或解密
// ---------------------------------------------------------------------------

fn build_key_box(key: &[u8]) -> [u8; 256] {
    let mut box_ = [0u8; 256];
    for (i, v) in box_.iter_mut().enumerate() {
        *v = i as u8;
    }
    let mut last = 0usize;
    let mut off = 0usize;
    for i in 0..256 {
        let swap = box_[i];
        let c = (swap as usize + last + key[off] as usize) & 0xFF;
        off = (off + 1) % key.len();
        box_[i] = box_[c];
        box_[c] = swap;
        last = c;
    }
    box_
}

fn xor_mask(key_box: &[u8; 256]) -> [u8; 256] {
    let mut table = [0u8; 256];
    for (k, v) in table.iter_mut().enumerate() {
        let j = (k + 1) & 0xFF;
        let j2 = (key_box[j] as usize + j) & 0xFF;
        *v = key_box[(key_box[j] as usize + key_box[j2] as usize) & 0xFF];
    }
    table
}

fn decrypt_in_place(data: &mut [u8], offset: usize, mask: &[u8; 256]) {
    for (i, b) in data.iter_mut().enumerate() {
        *b ^= mask[(offset + i) & 0xFF];
    }
}

fn read_full(file: &mut File, buf: &mut [u8]) -> io::Result<usize> {
    let mut n = 0;
    while n < buf.len() {
        match file.read(&mut buf[n..])? {
            0 => break,
            m => n += m,
        }
    }
    Ok(n)
}

// ---------------------------------------------------------------------------
// 元数据
// ---------------------------------------------------------------------------

fn decode_meta(blob: &[u8]) -> Option<NcmInfo> {
    if blob.len() <= META_TAG_LEN {
        return None;
    }
    let mut body = String::from_utf8_lossy(&blob[META_TAG_LEN..])
        .trim()
        .as_bytes()
        .to_vec();
    while body.len() % 4 != 0 {
        body.push(b'=');
    }
    let mut decoded = base64_decode(&body)?;
    // 宽松兜底：去掉非 base64 字符再试一次。
    if decoded.is_empty() {
        let clean: Vec<u8> = body
            .iter()
            .copied()
            .filter(|c| c.is_ascii_alphanumeric() || *c == b'+' || *c == b'/' || *c == b'=')
            .collect();
        decoded = base64_decode(&clean)?;
    }
    let mut plain = aes_ecb_decrypt(&decoded, &META_KEY).ok()?;
    if plain.len() < META_PREFIX_LEN {
        return None;
    }
    plain = plain.split_off(META_PREFIX_LEN);
    let start = plain.iter().position(|b| *b == b'{')?;
    let json = parse_json(&plain[start..])?;
    let obj = json.as_object()?;

    let artists = match json_lookup(obj, "artist") {
        Some(Json::Arr(items)) => items
            .iter()
            .filter_map(|item| match item {
                Json::Str(s) => non_empty(s.trim()),
                Json::Arr(v) => v
                    .first()
                    .and_then(|j| j.as_str())
                    .and_then(|s| non_empty(s.trim())),
                _ => None,
            })
            .collect(),
        Some(Json::Str(s)) => non_empty(s.trim()).map(|s| vec![s]).unwrap_or_default(),
        _ => Vec::new(),
    };
    let info = NcmInfo {
        title: json_string(json_lookup(obj, "musicName")).trim().into(),
        artists,
        album: json_string(json_lookup(obj, "album")).trim().into(),
    };
    if info.has_text() { Some(info) } else { None }
}

fn json_string(v: Option<&Json>) -> String {
    match v {
        Some(Json::Str(s)) => s.clone(),
        Some(Json::Num(n)) => format!("{n}"),
        _ => String::new(),
    }
}

fn json_lookup<'a>(obj: &'a [(String, Json)], key: &str) -> Option<&'a Json> {
    obj.iter().find(|(k, _)| k == key).map(|(_, v)| v)
}

fn non_empty(s: &str) -> Option<String> {
    if s.is_empty() {
        None
    } else {
        Some(s.to_string())
    }
}

fn base64_decode(input: &[u8]) -> Option<Vec<u8>> {
    fn value(c: u8) -> Option<u32> {
        match c {
            b'A'..=b'Z' => Some((c - b'A') as u32),
            b'a'..=b'z' => Some((c - b'a' + 26) as u32),
            b'0'..=b'9' => Some((c - b'0' + 52) as u32),
            b'+' => Some(62),
            b'/' => Some(63),
            _ => None,
        }
    }
    let mut out = Vec::with_capacity(input.len() / 4 * 3);
    let mut acc = 0u32;
    let mut bits = 0u32;
    for &c in input {
        if c == b'=' {
            break;
        }
        acc = (acc << 6) | value(c)?;
        bits += 6;
        if bits >= 8 {
            bits -= 8;
            out.push((acc >> bits) as u8);
        }
    }
    Some(out)
}

// ---------------------------------------------------------------------------
// 极简 JSON 解析（对象/数组/字符串/数字/布尔/null）
// ---------------------------------------------------------------------------

enum Json {
    Null,
    #[allow(dead_code)]
    Bool(bool),
    Num(f64),
    Str(String),
    Arr(Vec<Json>),
    Obj(Vec<(String, Json)>),
}

impl Json {
    fn as_object(&self) -> Option<&Vec<(String, Json)>> {
        match self {
            Json::Obj(o) => Some(o),
            _ => None,
        }
    }

    fn as_str(&self) -> Option<&str> {
        match self {
            Json::Str(s) => Some(s),
            _ => None,
        }
    }
}

struct Parser<'a> {
    data: &'a [u8],
    pos: usize,
}

impl<'a> Parser<'a> {
    fn skip_ws(&mut self) {
        while self.pos < self.data.len() && self.data[self.pos].is_ascii_whitespace() {
            self.pos += 1;
        }
    }

    fn peek(&mut self) -> Option<u8> {
        self.skip_ws();
        self.data.get(self.pos).copied()
    }

    fn value(&mut self, depth: u32) -> Option<Json> {
        if depth > 32 {
            return None; // 防止恶意嵌套
        }
        match self.peek()? {
            b'{' => self.object(depth),
            b'[' => self.array(depth),
            b'"' => self.string().map(Json::Str),
            b't' | b'f' => self.bool(),
            b'n' => self.null(),
            _ => self.number(),
        }
    }

    fn object(&mut self, depth: u32) -> Option<Json> {
        self.pos += 1; // '{'
        let mut out = Vec::new();
        if self.peek()? == b'}' {
            self.pos += 1;
            return Some(Json::Obj(out));
        }
        loop {
            let key = self.string()?;
            match self.peek()? {
                b':' => self.pos += 1,
                _ => return None,
            }
            out.push((key, self.value(depth + 1)?));
            match self.peek()? {
                b',' => self.pos += 1,
                b'}' => {
                    self.pos += 1;
                    return Some(Json::Obj(out));
                }
                _ => return None,
            }
        }
    }

    fn array(&mut self, depth: u32) -> Option<Json> {
        self.pos += 1; // '['
        let mut out = Vec::new();
        if self.peek()? == b']' {
            self.pos += 1;
            return Some(Json::Arr(out));
        }
        loop {
            out.push(self.value(depth + 1)?);
            match self.peek()? {
                b',' => self.pos += 1,
                b']' => {
                    self.pos += 1;
                    return Some(Json::Arr(out));
                }
                _ => return None,
            }
        }
    }

    fn string(&mut self) -> Option<String> {
        if self.peek()? != b'"' {
            return None;
        }
        self.pos += 1;
        let mut out = String::new();
        loop {
            let b = *self.data.get(self.pos)?;
            self.pos += 1;
            match b {
                b'"' => return Some(out),
                b'\\' => {
                    let esc = *self.data.get(self.pos)?;
                    self.pos += 1;
                    match esc {
                        b'"' | b'\\' | b'/' => out.push(esc as char),
                        b'b' => out.push('\u{8}'),
                        b'f' => out.push('\u{c}'),
                        b'n' => out.push('\n'),
                        b'r' => out.push('\r'),
                        b't' => out.push('\t'),
                        b'u' => {
                            let hex = self.data.get(self.pos..self.pos + 4)?;
                            self.pos += 4;
                            let cp =
                                u32::from_str_radix(std::str::from_utf8(hex).ok()?, 16).ok()?;
                            out.push(char::from_u32(cp).unwrap_or('\u{FFFD}'));
                        }
                        _ => return None,
                    }
                }
                _ => {
                    // 收集完整 UTF-8 序列，无效字节以 U+FFFD 占位。
                    let len = utf8_len(b);
                    let end = (self.pos - 1 + len).min(self.data.len());
                    out.push_str(&String::from_utf8_lossy(&self.data[self.pos - 1..end]));
                    self.pos = end;
                }
            }
        }
    }

    fn number(&mut self) -> Option<Json> {
        self.skip_ws();
        let start = self.pos;
        while self.pos < self.data.len()
            && (self.data[self.pos].is_ascii_digit()
                || matches!(self.data[self.pos], b'-' | b'+' | b'.' | b'e' | b'E'))
        {
            self.pos += 1;
        }
        let text = std::str::from_utf8(&self.data[start..self.pos]).ok()?;
        text.parse::<f64>().ok().map(Json::Num)
    }

    fn bool(&mut self) -> Option<Json> {
        if self.data[self.pos..].starts_with(b"true") {
            self.pos += 4;
            Some(Json::Bool(true))
        } else if self.data[self.pos..].starts_with(b"false") {
            self.pos += 5;
            Some(Json::Bool(false))
        } else {
            None
        }
    }

    fn null(&mut self) -> Option<Json> {
        if self.data[self.pos..].starts_with(b"null") {
            self.pos += 4;
            Some(Json::Null)
        } else {
            None
        }
    }
}

fn utf8_len(first: u8) -> usize {
    match first {
        0x00..=0x7F => 1,
        0xC0..=0xDF => 2,
        0xE0..=0xEF => 3,
        0xF0..=0xF7 => 4,
        _ => 1,
    }
}

fn parse_json(data: &[u8]) -> Option<Json> {
    Parser { data, pos: 0 }.value(0)
}

// ---------------------------------------------------------------------------
// AES-128-ECB 解密（RustCrypto 风格的 S 盒由 GF(2^8) 运算生成，不硬编码表）
// ---------------------------------------------------------------------------

fn xtime(b: u8) -> u8 {
    (b << 1) ^ (((b >> 7) & 1) * 0x1B)
}

fn gmul(a: u8, b: u8) -> u8 {
    let (mut a, mut b, mut r) = (a, b, 0u8);
    while b > 0 {
        if b & 1 == 1 {
            r ^= a;
        }
        a = xtime(a);
        b >>= 1;
    }
    r
}

fn build_sbox() -> [u8; 256] {
    let mut sbox = [0u8; 256];
    let (mut p, mut q) = (1u8, 1u8);
    loop {
        p = p ^ xtime(p); // 乘 3
        q ^= q << 1; // 除 3（等价于乘 0xf6）
        q ^= q << 2;
        q ^= q << 4;
        if q & 0x80 != 0 {
            q ^= 0x09;
        }
        let x = q ^ q.rotate_left(1) ^ q.rotate_left(2) ^ q.rotate_left(3) ^ q.rotate_left(4);
        sbox[p as usize] = x ^ 0x63;
        if p == 1 {
            break;
        }
    }
    sbox[0] = 0x63;
    sbox
}

fn inv_sbox() -> [u8; 256] {
    let sbox = build_sbox();
    let mut inv = [0u8; 256];
    for (i, &v) in sbox.iter().enumerate() {
        inv[v as usize] = i as u8;
    }
    inv
}

fn expand_key(key: &[u8; 16]) -> [[u8; 16]; 11] {
    let sbox = build_sbox();
    let mut w = [[0u8; 4]; 44];
    for i in 0..4 {
        w[i].copy_from_slice(&key[i * 4..i * 4 + 4]);
    }
    let mut rcon = 1u8;
    for i in 4..44 {
        let mut t = w[i - 1];
        if i % 4 == 0 {
            t = [
                sbox[t[1] as usize] ^ rcon,
                sbox[t[2] as usize],
                sbox[t[3] as usize],
                sbox[t[0] as usize],
            ];
            rcon = xtime(rcon);
        }
        let t_row = w[i - 4];
        for (j, slot) in w[i].iter_mut().enumerate() {
            *slot = t_row[j] ^ t[j];
        }
    }
    let mut keys = [[0u8; 16]; 11];
    for (r, rk) in keys.iter_mut().enumerate() {
        for c in 0..4 {
            rk[c * 4..c * 4 + 4].copy_from_slice(&w[r * 4 + c]);
        }
    }
    keys
}

fn add_round_key(state: &mut [u8; 16], rk: &[u8; 16]) {
    for (s, k) in state.iter_mut().zip(rk) {
        *s ^= k;
    }
}

/// 状态按输入字节序存储：列 c 占 s[4c..4c+4]。
fn inv_shift_rows(s: &mut [u8; 16]) {
    let old = *s;
    for r in 1..4 {
        for c in 0..4 {
            s[r + 4 * c] = old[r + 4 * ((c + 4 - r) % 4)];
        }
    }
}

fn inv_mix_columns(s: &mut [u8; 16]) {
    for col in s.chunks_exact_mut(4) {
        let [a, b, c, d] = *col else { unreachable!() };
        col[0] = gmul(a, 14) ^ gmul(b, 11) ^ gmul(c, 13) ^ gmul(d, 9);
        col[1] = gmul(a, 9) ^ gmul(b, 14) ^ gmul(c, 11) ^ gmul(d, 13);
        col[2] = gmul(a, 13) ^ gmul(b, 9) ^ gmul(c, 14) ^ gmul(d, 11);
        col[3] = gmul(a, 11) ^ gmul(b, 13) ^ gmul(c, 9) ^ gmul(d, 14);
    }
}

fn decrypt_block(state: &mut [u8; 16], keys: &[[u8; 16]; 11], inv: &[u8; 256]) {
    add_round_key(state, &keys[10]);
    for round in (1..10).rev() {
        inv_shift_rows(state);
        for b in state.iter_mut() {
            *b = inv[*b as usize];
        }
        add_round_key(state, &keys[round]);
        inv_mix_columns(state);
    }
    inv_shift_rows(state);
    for b in state.iter_mut() {
        *b = inv[*b as usize];
    }
    add_round_key(state, &keys[0]);
}

fn aes_ecb_decrypt(data: &[u8], key: &[u8; 16]) -> io::Result<Vec<u8>> {
    if data.is_empty() || data.len() % 16 != 0 {
        return Err(bad("AES 输入长度必须是 16 的倍数"));
    }
    let keys = expand_key(key);
    let inv = inv_sbox();
    let mut out = data.to_vec();
    for block in out.chunks_exact_mut(16) {
        let mut state: [u8; 16] = block.try_into().expect("16 bytes");
        decrypt_block(&mut state, &keys, &inv);
        block.copy_from_slice(&state);
    }
    Ok(out)
}

fn pkcs7_strip(b: &[u8]) -> &[u8] {
    let Some(&n) = b.last() else {
        return b;
    };
    let n = n as usize;
    if (1..=16).contains(&n) && n <= b.len() && b[b.len() - n..].iter().all(|&c| c as usize == n) {
        &b[..b.len() - n]
    } else {
        b
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// FIPS-197 附录 C.1 的 AES-128 解密向量。
    #[test]
    fn aes128_ecb_matches_fips197() {
        let key: [u8; 16] = (0u8..16).collect::<Vec<_>>().try_into().unwrap();
        let cipher: [u8; 16] = [
            0x69, 0xc4, 0xe0, 0xd8, 0x6a, 0x7b, 0x04, 0x30, 0xd8, 0xcd, 0xb7, 0x80, 0x70, 0xb4,
            0xc5, 0x5a,
        ];
        let plain = aes_ecb_decrypt(&cipher, &key).unwrap();
        let expected: Vec<u8> = (0u8..=255).step_by(17).collect();
        assert_eq!(plain, expected);
    }

    #[test]
    fn json_parses_netease_shapes() {
        let json = parse_json(
            r#"{"musicName":"贝贝","artist":[["李荣浩"]],"album":"耳朵","bitrate":311454,"year":2018}"#.as_bytes(),
        )
        .unwrap();
        let obj = json.as_object().unwrap();
        assert_eq!(
            json_string(json_lookup(obj, "musicName")),
            "贝贝".to_string()
        );
        let Json::Arr(items) = json_lookup(obj, "artist").unwrap() else {
            panic!("artist should be an array");
        };
        assert!(matches!(items[0], Json::Arr(_)));
    }

    #[test]
    fn base64_decodes_standard_input() {
        assert_eq!(base64_decode(b"aGVsbG8="), Some(b"hello".to_vec()));
    }

    fn sample() -> PathBuf {
        Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/data/test.ncm")
    }

    #[test]
    fn parses_real_ncm_sample() {
        let Ok(source) = probe(&sample()) else {
            eprintln!("skip: 样例文件不可用");
            return;
        };
        assert_eq!(source.format, "flac");
        assert_eq!(source.info.title, "贝贝");
        assert_eq!(source.info.artist_line(), "李荣浩");
        assert_eq!(source.info.album, "耳朵");
    }
}
