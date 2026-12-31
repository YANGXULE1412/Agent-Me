#![allow(dead_code)]

use base64::engine::general_purpose::STANDARD as BASE64_STANDARD;
use base64::Engine;

pub const MAX_SCREENSHOT_BYTES: usize = 8 * 1024 * 1024;
pub const MAX_CLIPBOARD_TEXT_CHARS: usize = 32_768;
pub const DEFAULT_DOUBLE_COPY_WINDOW_MS: u64 = 450;

const PNG_SIGNATURE: [u8; 8] = [137, 80, 78, 71, 13, 10, 26, 10];

/// Returns `true` when two copy events happen within `window_ms` of each other.
/// Guards against missing timestamps, zero windows, and backward clock jumps.
pub fn is_double_copy_triggered(prev_ms: Option<u64>, now_ms: u64, window_ms: u64) -> bool {
    let Some(prev) = prev_ms else {
        return false;
    };
    if window_ms == 0 || now_ms < prev {
        return false;
    }
    now_ms - prev <= window_ms
}

/// Pure helper deciding whether an interactive region screenshot succeeded, was cancelled,
/// or failed unexpectedly.
pub fn classify_screencapture_outcome(
    exit_success: bool,
    file_len: Option<usize>,
) -> Result<Option<usize>, String> {
    if !exit_success {
        return Ok(None);
    }
    match file_len {
        None | Some(0) => Ok(None),
        Some(len) if len > MAX_SCREENSHOT_BYTES => Err(format!(
            "截图体积超过 {} MB 上限（实际 {:.2} MB）",
            MAX_SCREENSHOT_BYTES / (1024 * 1024),
            len as f64 / (1024.0 * 1024.0)
        )),
        Some(len) => Ok(Some(len)),
    }
}

/// Validates PNG header + size cap and returns standard base64 payload.
pub fn encode_png_base64_bounded(bytes: &[u8], max_bytes: usize) -> Result<String, String> {
    if bytes.is_empty() {
        return Err("截图数据为空".to_string());
    }
    if bytes.len() > max_bytes {
        return Err(format!(
            "截图大小 ({} bytes) 超过上限 ({} bytes)",
            bytes.len(),
            max_bytes
        ));
    }
    if bytes.len() < PNG_SIGNATURE.len() || bytes[..8] != PNG_SIGNATURE {
        return Err("截图数据不是有效的 PNG 格式".to_string());
    }
    Ok(BASE64_STANDARD.encode(bytes))
}

/// Truncates clipboard text safely on a UTF-8 character boundary.
pub fn truncate_clipboard_text(text: &str, max_chars: usize) -> String {
    if max_chars == 0 {
        return String::new();
    }
    let cleaned = text.trim_end_matches('\0');
    let mut iter = cleaned.char_indices();
    if let Some((byte_idx, _)) = iter.nth(max_chars) {
        cleaned[..byte_idx].to_string()
    } else {
        cleaned.to_string()
    }
}

/// Zero-dependency pure Rust RGBA8 -> PNG encoder (stored DEFLATE blocks).
/// Ready for Windows clipboard image capture if `arboard`'s `image-data` feature is enabled.
pub fn encode_rgba_to_png(width: u32, height: u32, rgba: &[u8]) -> Result<Vec<u8>, String> {
    let expected = (width as usize)
        .checked_mul(height as usize)
        .and_then(|px| px.checked_mul(4))
        .ok_or_else(|| "图片尺寸溢出".to_string())?;
    if width == 0 || height == 0 || rgba.len() != expected {
        return Err("RGBA 图片尺寸与字节长度不匹配".to_string());
    }
    let row_bytes = (width as usize) * 4;
    let raw_len = (row_bytes + 1)
        .checked_mul(height as usize)
        .ok_or_else(|| "PNG 缓冲区尺寸溢出".to_string())?;
    if raw_len > MAX_SCREENSHOT_BYTES {
        return Err("原始图片数据超过截图上限".to_string());
    }

    let mut raw = Vec::with_capacity(raw_len);
    for row in rgba.chunks_exact(row_bytes) {
        raw.push(0u8); // filter type 0 (None)
        raw.extend_from_slice(row);
    }

    let zlib = wrap_zlib_stored(&raw);
    let mut out = Vec::with_capacity(8 + 25 + zlib.len() + 24);
    out.extend_from_slice(&PNG_SIGNATURE);

    let mut ihdr = Vec::with_capacity(13);
    ihdr.extend_from_slice(&width.to_be_bytes());
    ihdr.extend_from_slice(&height.to_be_bytes());
    ihdr.push(8); // bit depth
    ihdr.push(6); // color type RGBA
    ihdr.push(0); // compression
    ihdr.push(0); // filter
    ihdr.push(0); // interlace
    write_png_chunk(&mut out, b"IHDR", &ihdr);
    write_png_chunk(&mut out, b"IDAT", &zlib);
    write_png_chunk(&mut out, b"IEND", &[]);
    Ok(out)
}

fn wrap_zlib_stored(data: &[u8]) -> Vec<u8> {
    let mut out = Vec::with_capacity(data.len() + (data.len() / 65535 + 1) * 5 + 6);
    out.push(0x78); // CMF: deflate, 32K window
    out.push(0x01); // FLG: no preset dict, fastest

    if data.is_empty() {
        out.push(0x01); // BFINAL=1, BTYPE=00 (stored)
        out.extend_from_slice(&0u16.to_le_bytes());
        out.extend_from_slice(&(!0u16).to_le_bytes());
    } else {
        let mut offset = 0usize;
        while offset < data.len() {
            let chunk_len = (data.len() - offset).min(65_535);
            let is_final = offset + chunk_len == data.len();
            out.push(if is_final { 0x01 } else { 0x00 });
            let len_u16 = chunk_len as u16;
            out.extend_from_slice(&len_u16.to_le_bytes());
            out.extend_from_slice(&(!len_u16).to_le_bytes());
            out.extend_from_slice(&data[offset..offset + chunk_len]);
            offset += chunk_len;
        }
    }

    let adler = adler32(data);
    out.extend_from_slice(&adler.to_be_bytes());
    out
}

fn write_png_chunk(out: &mut Vec<u8>, kind: &[u8; 4], data: &[u8]) {
    out.extend_from_slice(&(data.len() as u32).to_be_bytes());
    out.extend_from_slice(kind);
    out.extend_from_slice(data);
    let mut crc = 0xFFFF_FFFFu32;
    crc = crc32_update(crc, kind);
    crc = crc32_update(crc, data);
    out.extend_from_slice(&(!crc).to_be_bytes());
}

fn crc32_update(mut crc: u32, data: &[u8]) -> u32 {
    for &byte in data {
        crc ^= byte as u32;
        for _ in 0..8 {
            if (crc & 1) != 0 {
                crc = (crc >> 1) ^ 0xEDB8_8320;
            } else {
                crc >>= 1;
            }
        }
    }
    crc
}

fn adler32(data: &[u8]) -> u32 {
    const MOD_ADLER: u32 = 65_521;
    let mut a = 1u32;
    let mut b = 0u32;
    for &byte in data {
        a = (a + byte as u32) % MOD_ADLER;
        b = (b + a) % MOD_ADLER;
    }
    (b << 16) | a
}

#[cfg(target_os = "macos")]
struct TempFileGuard(std::path::PathBuf);

#[cfg(target_os = "macos")]
impl Drop for TempFileGuard {
    fn drop(&mut self) {
        let _ = std::fs::remove_file(&self.0);
    }
}

/// Captures an interactive region screenshot as standard base64-encoded PNG.
/// - macOS: invokes `/usr/sbin/screencapture -i -x <tmp.png>`, cleans temp file unconditionally,
///   and returns `Ok(None)` when cancelled (e.g. Esc).
/// - Windows: `Cargo.toml` currently pins `arboard` with `default-features = false` (without
///   `image-data`), so this returns a clear error until `image-data` is enabled.
/// - Mobile / Linux: returns an unsupported error stub.
#[cfg(target_os = "macos")]
pub fn capture_region_screenshot_base64() -> Result<Option<String>, String> {
    let tmp_path = std::env::temp_dir().join(format!(
        "agentme-capture-{}.png",
        uuid::Uuid::new_v4()
    ));
    let _guard = TempFileGuard(tmp_path.clone());

    let status = std::process::Command::new("/usr/sbin/screencapture")
        .arg("-i")
        .arg("-x")
        .arg(&tmp_path)
        .status()
        .map_err(|err| format!("启动 macOS 截图工具失败: {err}"))?;

    let file_len = std::fs::metadata(&tmp_path).ok().map(|m| m.len() as usize);
    if classify_screencapture_outcome(status.success(), file_len)?.is_none() {
        return Ok(None);
    }

    let bytes = std::fs::read(&tmp_path)
        .map_err(|err| format!("读取截图临时文件失败: {err}"))?;
    let b64 = encode_png_base64_bounded(&bytes, MAX_SCREENSHOT_BYTES)?;
    Ok(Some(b64))
}

#[cfg(target_os = "windows")]
pub fn capture_region_screenshot_base64() -> Result<Option<String>, String> {
    Err("Windows 剪贴板图片截图需在 src-tauri/Cargo.toml 为 arboard 启用 image-data 特性（已内置 encode_rgba_to_png 可直接衔接）".to_string())
}

#[cfg(not(any(target_os = "macos", target_os = "windows")))]
pub fn capture_region_screenshot_base64() -> Result<Option<String>, String> {
    Err("当前平台暂不支持区域截图".to_string())
}

/// Safely reads plain text from the system clipboard bounded to `MAX_CLIPBOARD_TEXT_CHARS`.
#[cfg(any(target_os = "macos", target_os = "windows"))]
pub fn read_clipboard_text_safe() -> Result<Option<String>, String> {
    let mut clipboard = arboard::Clipboard::new()
        .map_err(|err| format!("无法访问系统剪贴板: {err}"))?;
    match clipboard.get_text() {
        Ok(text) => {
            let trimmed = truncate_clipboard_text(&text, MAX_CLIPBOARD_TEXT_CHARS);
            if trimmed.trim().is_empty() {
                Ok(None)
            } else {
                Ok(Some(trimmed))
            }
        }
        Err(arboard::Error::ContentNotAvailable) => Ok(None),
        Err(err) => Err(format!("读取剪贴板文本失败: {err}")),
    }
}

#[cfg(not(any(target_os = "macos", target_os = "windows")))]
pub fn read_clipboard_text_safe() -> Result<Option<String>, String> {
    Err("当前平台暂不支持桌面剪贴板读取".to_string())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn double_copy_timing_window_behaves_correctly() {
        assert!(!is_double_copy_triggered(None, 1000, DEFAULT_DOUBLE_COPY_WINDOW_MS));
        assert!(is_double_copy_triggered(Some(1000), 1200, 450));
        assert!(is_double_copy_triggered(Some(1000), 1450, 450));
        assert!(!is_double_copy_triggered(Some(1000), 1451, 450));
        // Backward clock jump and zero window must not trigger.
        assert!(!is_double_copy_triggered(Some(2000), 1999, 450));
        assert!(!is_double_copy_triggered(Some(1000), 1000, 0));
    }

    #[test]
    fn cancellation_and_size_caps_are_handled_cleanly() {
        assert_eq!(classify_screencapture_outcome(false, None), Ok(None));
        assert_eq!(classify_screencapture_outcome(false, Some(100)), Ok(None));
        assert_eq!(classify_screencapture_outcome(true, None), Ok(None));
        assert_eq!(classify_screencapture_outcome(true, Some(0)), Ok(None));
        assert_eq!(classify_screencapture_outcome(true, Some(2048)), Ok(Some(2048)));
        assert!(classify_screencapture_outcome(true, Some(MAX_SCREENSHOT_BYTES + 1)).is_err());
    }

    #[test]
    fn encode_png_validates_signature_and_size_limit() {
        let png = encode_rgba_to_png(1, 1, &[255, 0, 0, 255]).expect("encode 1x1 png");
        assert_eq!(&png[..8], &PNG_SIGNATURE);
        assert!(png.windows(4).any(|w| w == b"IHDR"));
        assert!(png.windows(4).any(|w| w == b"IDAT"));
        assert!(png.windows(4).any(|w| w == b"IEND"));

        let b64 = encode_png_base64_bounded(&png, 1024).expect("base64 ok");
        assert!(!b64.is_empty());
        let decoded = BASE64_STANDARD.decode(&b64).expect("decode ok");
        assert_eq!(decoded, png);

        assert!(encode_png_base64_bounded(&png, 10).is_err());
        assert!(encode_png_base64_bounded(b"not a png file", 1024).is_err());
        assert!(encode_png_base64_bounded(&[], 1024).is_err());
    }

    #[test]
    fn clipboard_truncation_respects_utf8_boundaries() {
        let text = "你好世界12345\0\0";
        assert_eq!(truncate_clipboard_text(text, 4), "你好世界");
        assert_eq!(truncate_clipboard_text(text, 100), "你好世界12345");
        assert_eq!(truncate_clipboard_text(text, 0), "");
    }

    #[cfg(target_os = "macos")]
    #[test]
    fn temp_file_guard_cleans_up_on_drop() {
        let path = std::env::temp_dir().join(format!(
            "agentme-capture-test-{}.png",
            uuid::Uuid::new_v4()
        ));
        std::fs::write(&path, b"tmp").expect("write tmp");
        assert!(path.exists());
        {
            let _guard = TempFileGuard(path.clone());
        }
        assert!(!path.exists());
    }
}
