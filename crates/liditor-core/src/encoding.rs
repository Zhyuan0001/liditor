//! Reading and writing files: encoding detection, BOM handling and line endings.
//!
//! Internally every buffer is UTF-8 with `\n`. Files are decoded on open and encoded on save
//! according to the document's encoding, BOM and EOL. Bytes that are not valid UTF-8 are not
//! silently rewritten: the file opens as read-only until the user explicitly picks an encoding.
//!
//! 中文模块导读（编码、BOM、换行与原子写入）：
//! - 铁律：编辑器内存里永远是「UTF-8 + LF + 无 BOM 字符」，磁盘格式只在 `decode`（打开）和 `encode`（保存）两个边界转换。
//! - 安全底线（适合答辩展开）：非 UTF-8 且无 BOM 的字节流先按 Windows-1252 解码并打上 `lossy = true`，文档进入只读保护，绝不悄悄把 GBK 文件另存成乱码。
//! - 写盘安全：`write_bytes_atomic` 先写同目录隐藏临时文件并 `sync_all` 刷盘，再原子 `rename` 覆盖目标文件，中途断电/崩溃也不会留下半截文件。

use std::path::Path;

use encoding_rs::{Encoding as RsEncoding, GB18030, SHIFT_JIS, UTF_16BE, UTF_16LE, WINDOWS_1252};

use crate::text::{Eol, normalize_newlines, with_eol};

/// A text encoding Liditor can read and write.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
/// 支持的文件编码枚举。`Gbk` 底层实际使用 GB18030 解码器（向后兼容 GBK/GB2312 的超集）。
pub enum TextEncoding {
    Utf8,
    Utf16Le,
    Utf16Be,
    Gbk,
    ShiftJis,
    Latin1,
}

impl TextEncoding {
    pub fn label(self) -> &'static str {
        match self {
            TextEncoding::Utf8 => "UTF-8",
            TextEncoding::Utf16Le => "UTF-16 LE",
            TextEncoding::Utf16Be => "UTF-16 BE",
            TextEncoding::Gbk => "GBK",
            TextEncoding::ShiftJis => "Shift-JIS",
            TextEncoding::Latin1 => "Latin-1",
        }
    }

    /// Parse a user-facing encoding name (config value or `Reopen with Encoding` argument).
    /// 把用户输入的编码名（如 "gb2312"、"utf-16le"）归一化后映射到枚举，去掉 `-`/`_`/空格并忽略大小写。
    pub fn parse(name: &str) -> Option<TextEncoding> {
        let key: String = name.chars().filter(|c| !matches!(c, '-' | '_' | ' ')).map(|c| c.to_ascii_lowercase()).collect();
        match key.as_str() {
            "utf8" => Some(TextEncoding::Utf8),
            "utf16le" => Some(TextEncoding::Utf16Le),
            "utf16be" => Some(TextEncoding::Utf16Be),
            "gbk" | "gb2312" | "gb18030" => Some(TextEncoding::Gbk),
            "shiftjis" | "sjis" => Some(TextEncoding::ShiftJis),
            "latin1" | "iso88591" | "windows1252" => Some(TextEncoding::Latin1),
            _ => None,
        }
    }

    /// 返回 `encoding_rs` 库对应的解码器实例。注意 UTF-16 只用于解码——`encoding_rs` 的输出编码固定为 UTF-8，所以 `encode` 里 UTF-16 要手写编码。
    fn codec(self) -> &'static RsEncoding {
        match self {
            TextEncoding::Utf8 => encoding_rs::UTF_8,
            TextEncoding::Utf16Le => UTF_16LE,
            TextEncoding::Utf16Be => UTF_16BE,
            TextEncoding::Gbk => GB18030,
            TextEncoding::ShiftJis => SHIFT_JIS,
            TextEncoding::Latin1 => WINDOWS_1252,
        }
    }

    /// 各编码对应的字节顺序标记（BOM）魔数。UTF-8 是 `EF BB BF`，UTF-16LE 是 `FF FE`，UTF-16BE 是 `FE FF`；GBK/Shift-JIS/Latin-1 无标准 BOM。
    fn bom_bytes(self) -> &'static [u8] {
        match self {
            TextEncoding::Utf8 => &[0xEF, 0xBB, 0xBF],
            TextEncoding::Utf16Le => &[0xFF, 0xFE],
            TextEncoding::Utf16Be => &[0xFE, 0xFF],
            _ => &[],
        }
    }
}

/// The result of decoding a file.
#[derive(Clone, Debug, PartialEq, Eq)]
/// 文件解码结果载体。除文本外还携带磁盘原始属性（EOL/BOM/编码），保存时原样恢复，做到「原格式进、原格式出」。
pub struct Decoded {
    /// Normalized text: LF line endings, no BOM character.
    pub text: String,
    pub eol: Eol,
    pub bom: bool,
    pub encoding: TextEncoding,
    /// True when the bytes were not valid in the detected encoding and were decoded lossily.
    /// Such a buffer must not be saved back over the file without an explicit decision.
    pub lossy: bool,
}

/// Detect the encoding of a byte slice: BOM first, then strict UTF-8. Returns the encoding, whether
/// a BOM is present and the BOM length. `None` means the bytes are not valid UTF-8 and carry no
/// recognized BOM.
pub fn detect(bytes: &[u8]) -> (TextEncoding, bool, usize) {
    if bytes.starts_with(&[0xEF, 0xBB, 0xBF]) {
        return (TextEncoding::Utf8, true, 3);
    }
    if bytes.starts_with(&[0xFF, 0xFE]) {
        return (TextEncoding::Utf16Le, true, 2);
    }
    if bytes.starts_with(&[0xFE, 0xFF]) {
        return (TextEncoding::Utf16Be, true, 2);
    }
    (TextEncoding::Utf8, false, 0)
}

/// Decode a file's bytes. With `forced` the bytes are decoded with that encoding (the user asked
/// for it, so the result is never marked lossy). Without it, BOM-marked UTF-8/UTF-16 and valid
/// UTF-8 are accepted; anything else is decoded as Windows-1252 and marked lossy, leaving the
/// buffer read-only until the user chooses an encoding.
/// 把磁盘字节解码成内存中的 LF UTF-8 文本。
/// 分支逻辑：`forced` 为 `Some`（用户手动指定编码重开）时按用户指定解码且**不标 lossy**（尊重显式选择）；为 `None` 时先看 BOM，再试严格 `std::str::from_utf8` 校验，失败则退回 Windows-1252 并标 `lossy = true`。
/// 答辩亮点：故意不把 `lossy` 标成可保存状态，防止把中文 GBK 文件当 Latin-1 误解码后一键保存毁文件。
pub fn decode(bytes: &[u8], forced: Option<TextEncoding>) -> Decoded {
    if let Some(enc) = forced {
        let (body, bom) = match enc.bom_bytes() {
            b if !b.is_empty() && bytes.starts_with(b) => (&bytes[b.len()..], true),
            _ => (bytes, false),
        };
        let text = decode_with(enc, body).0;
        return finish(text, enc, bom, false);
    }
    let (enc, bom, bom_len) = detect(bytes);
    let body = &bytes[bom_len..];
    match enc {
        TextEncoding::Utf8 => match std::str::from_utf8(body) {
            Ok(s) => finish(s.to_string(), TextEncoding::Utf8, bom, false),
            Err(_) => {
                // UTF-8 严格校验失败：临时用 Windows-1252（每个字节都映射到确定字符，零丢失可预览）显示给用户，但打上 `lossy = true` 锁死直接覆盖保存。
                let (text, _, _) = WINDOWS_1252.decode(body);
                let mut d = finish(text.into_owned(), TextEncoding::Latin1, bom, true);
                d.encoding = TextEncoding::Utf8;
                d
            }
        },
        TextEncoding::Utf16Le | TextEncoding::Utf16Be => {
            let (text, had_errors) = decode_with(enc, body);
            finish(text, enc, true, had_errors)
        }
        _ => finish(decode_with(enc, body).0, enc, bom, false),
    }
}

fn decode_with(enc: TextEncoding, body: &[u8]) -> (String, bool) {
    let (text, _used, errors) = enc.codec().decode(body);
    (text.into_owned(), errors)
}

/// 统一收尾：剥掉解码后残留的 U+FEFF 字符（BOM 解码后也会变成 U+FEFF 不可见字符），归一化换行并记录原文件是 LF 还是 CRLF。
fn finish(raw: String, encoding: TextEncoding, bom: bool, lossy: bool) -> Decoded {
    let raw = raw.strip_prefix('\u{feff}').unwrap_or(&raw).to_string();
    let (text, crlf) = normalize_newlines(&raw);
    Decoded { text, eol: if crlf { Eol::Crlf } else { Eol::Lf }, bom, encoding, lossy }
}

/// Encode buffer text (UTF-8, LF line endings) into the bytes to write to disk.
/// 保存方向：把内存中的 LF UTF-8 文本编码回目标磁盘字节序列。
/// 顺序：先按 `eol` 把 `\n` 换回 `\r\n`，再按编码转成字节，最后在开头补回 BOM（若 `bom == true`）。
pub fn encode(text: &str, eol: Eol, bom: bool, encoding: TextEncoding) -> Vec<u8> {
    let styled = with_eol(text, eol);
    match encoding {
        TextEncoding::Utf8 => {
            let mut out = Vec::with_capacity(styled.len() + 3);
            if bom {
                out.extend_from_slice(&[0xEF, 0xBB, 0xBF]);
            }
            out.extend_from_slice(styled.as_bytes());
            out
        }
        TextEncoding::Utf16Le | TextEncoding::Utf16Be => {
            // encoding_rs decodes UTF-16 but has no UTF-16 encoder (its output encoding is UTF-8),
            // so the code units are written out directly.
            let le = encoding == TextEncoding::Utf16Le;
            let mut out = Vec::with_capacity(styled.len() * 2 + 2);
            if bom {
                out.extend_from_slice(encoding.bom_bytes());
            }
            // Rust 标准库 `str::encode_utf16()` 逐个产出 u16 码元（emoji 自动展开为代理对两个码元），再按大小端拆成 2 个字节写入。
            for unit in styled.encode_utf16() {
                out.extend_from_slice(&if le { unit.to_le_bytes() } else { unit.to_be_bytes() });
            }
            out
        }
        _ => {
            let (body, _, _) = encoding.codec().encode(&styled);
            let mut out = Vec::with_capacity(body.len() + 2);
            if bom {
                out.extend_from_slice(encoding.bom_bytes());
            }
            out.extend_from_slice(&body);
            out
        }
    }
}

/// Read a file's bytes and decode them.
pub fn read_file(path: &Path, forced: Option<TextEncoding>) -> Result<Decoded, String> {
    let bytes = std::fs::read(path).map_err(|e| e.to_string())?;
    Ok(decode(&bytes, forced))
}

/// Write raw bytes to `path` atomically via a temp file in the same directory followed by a
/// rename. Keeps the target's existing permission bits (e.g. executable scripts) and never
/// leaves a half-written target behind on a mid-write failure.
/// 原子写文件核心实现（配置、文本文件、跨文件替换共用）。
/// 步骤拆解：① 确保父目录存在；② `create_new(true)` 独占创建 `.文件名.进程号.序号.tmp` 临时文件（避免并发写冲突，最多重试 16 次）；③ 写满字节并 `sync_all()` 强制刷入磁盘；④ 继承目标原文件权限位（保护 shell 脚本可执行权限）；⑤ `rename` 原子替换目标。
/// 为什么原子 rename 更安全？rename 在文件系统层面是原子操作，读者要么看到完整旧文件、要么看到完整新文件，绝不会读到写了一半的文件。
pub fn write_bytes_atomic(path: &Path, bytes: &[u8]) -> Result<(), String> {
    if let Some(parent) = path.parent() {
        if !parent.as_os_str().is_empty() {
            std::fs::create_dir_all(parent).map_err(|e| e.to_string())?;
        }
    }
    let dir = path.parent().filter(|p| !p.as_os_str().is_empty()).unwrap_or_else(|| std::path::Path::new("."));
    let name = path.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_else(|| "file".to_string());
    let mut tmp = None;
    for attempt in 0..16u32 {
        let cand = dir.join(format!(".{name}.{}.{}.tmp", std::process::id(), attempt));
        // `create_new(true)` 语义是「文件已存在就失败」，保证拿到的是全新独占临时文件，绝不误覆盖别人的文件。
        match std::fs::OpenOptions::new().write(true).create_new(true).open(&cand) {
            Ok(mut f) => {
                use std::io::Write as _;
                let wrote = f.write_all(bytes).and_then(|_| f.sync_all());
                drop(f);
                match wrote {
                    Ok(()) => {
                        tmp = Some(cand);
                        break;
                    }
                    Err(e) => {
                        let _ = std::fs::remove_file(&cand);
                        return Err(e.to_string());
                    }
                }
            }
            Err(e) if e.kind() == std::io::ErrorKind::AlreadyExists => continue,
            Err(e) => return Err(e.to_string()),
        }
    }
    let Some(tmp) = tmp else { return Err("could not create temporary file for atomic write".to_string()) };
    if let Ok(meta) = std::fs::metadata(path) {
        // 目标文件原本存在时，把它的权限元数据复制到临时文件上（否则新建临时文件的默认权限会覆盖掉脚本的可执行位）。
        let _ = std::fs::set_permissions(&tmp, meta.permissions());
    }
    // 原子替换落盘；若失败（如 Windows 上目标被其他进程占用句柄），清理临时文件避免残留 `.tmp` 垃圾。
    if let Err(e) = std::fs::rename(&tmp, path) {
        // Windows sometimes fails rename-over when another handle is open; clean up the temp file
        // so failed saves do not litter dotfiles next to user files.
        let _ = std::fs::remove_file(&tmp);
        return Err(e.to_string());
    }
    Ok(())
}

/// Encode and write a file, creating parent directories when needed.
/// 按指定编码/EOL/BOM 编码后原子写入。若目录不可写导致无法建临时文件，兜底直接 `fs::write`（兼容某些只给文件写权限的受限目录）。
pub fn write_file(path: &Path, text: &str, eol: Eol, bom: bool, encoding: TextEncoding) -> Result<(), String> {
    let bytes = encode(text, eol, bom, encoding);
    match write_bytes_atomic(path, &bytes) {
        Ok(()) => Ok(()),
        // Fallback for rare setups where the file itself is writable but its parent directory
        // is not (so creating/renaming a temp file fails).
        Err(_) => std::fs::write(path, bytes).map_err(|e| e.to_string()),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn utf8_with_and_without_bom() {
        let plain = decode(b"hello\nworld", None);
        assert_eq!(plain.text, "hello\nworld");
        assert!(!plain.bom);
        assert_eq!(plain.encoding, TextEncoding::Utf8);
        assert!(!plain.lossy);

        let with_bom = decode(&[0xEF, 0xBB, 0xBF, b'a', b'\r', b'\n', b'b'], None);
        assert!(with_bom.bom);
        assert_eq!(with_bom.text, "a\nb");
        assert_eq!(with_bom.eol, Eol::Crlf);
        assert_eq!(
            encode(&with_bom.text, with_bom.eol, with_bom.bom, with_bom.encoding),
            vec![0xEF, 0xBB, 0xBF, b'a', b'\r', b'\n', b'b']
        );
    }

    #[test]
    fn atomic_write_preserves_permissions_and_leaves_no_temp_files() {
        let dir = std::env::temp_dir().join(format!("liditor-atomic-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let p = dir.join("script.sh");
        std::fs::write(&p, b"#!/bin/sh\necho old\n").unwrap();
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            std::fs::set_permissions(&p, std::fs::Permissions::from_mode(0o755)).unwrap();
        }
        write_bytes_atomic(&p, b"#!/bin/sh\necho new\n").unwrap();
        assert_eq!(std::fs::read(&p).unwrap(), b"#!/bin/sh\necho new\n");
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            assert_eq!(std::fs::metadata(&p).unwrap().permissions().mode() & 0o777, 0o755);
        }
        let entries: Vec<_> = std::fs::read_dir(&dir).unwrap().map(|e| e.unwrap().file_name()).collect();
        assert_eq!(entries.len(), 1, "no temp files should remain: {entries:?}");
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn invalid_utf8_is_lossy_until_forced() {
        // "中文" encoded as GBK.
        let gbk = encode("中文", Eol::Lf, false, TextEncoding::Gbk);
        assert_eq!(gbk, vec![0xD6, 0xD0, 0xCE, 0xC4]);
        let guessed = decode(&gbk, None);
        assert!(guessed.lossy);
        assert_eq!(guessed.encoding, TextEncoding::Utf8);

        let forced = decode(&gbk, Some(TextEncoding::Gbk));
        assert!(!forced.lossy);
        assert_eq!(forced.text, "中文");
        assert_eq!(forced.encoding, TextEncoding::Gbk);
        assert_eq!(encode(&forced.text, Eol::Lf, false, TextEncoding::Gbk), gbk);
    }

    #[test]
    fn utf16_round_trip_with_bom() {
        for enc in [TextEncoding::Utf16Le, TextEncoding::Utf16Be] {
            let bytes = encode("alpha\nbeta", Eol::Crlf, true, enc);
            let decoded = decode(&bytes, None);
            assert_eq!(decoded.encoding, enc);
            assert!(decoded.bom);
            assert_eq!(decoded.eol, Eol::Crlf);
            assert_eq!(decoded.text, "alpha\nbeta");
            assert!(!decoded.lossy);
            assert_eq!(encode(&decoded.text, decoded.eol, decoded.bom, decoded.encoding), bytes);
        }
    }

    #[test]
    fn crlf_conversion() {
        assert_eq!(encode("a\nb\n", Eol::Crlf, false, TextEncoding::Utf8), b"a\r\nb\r\n");
        assert_eq!(encode("a\nb\n", Eol::Lf, false, TextEncoding::Utf8), b"a\nb\n");
    }

    #[test]
    fn encoding_names_parse() {
        assert_eq!(TextEncoding::parse("utf-8"), Some(TextEncoding::Utf8));
        assert_eq!(TextEncoding::parse("UTF_16LE"), Some(TextEncoding::Utf16Le));
        assert_eq!(TextEncoding::parse("gbk"), Some(TextEncoding::Gbk));
        assert_eq!(TextEncoding::parse("shift_jis"), Some(TextEncoding::ShiftJis));
        assert_eq!(TextEncoding::parse("latin1"), Some(TextEncoding::Latin1));
        assert_eq!(TextEncoding::parse("klingon"), None);
    }
}
