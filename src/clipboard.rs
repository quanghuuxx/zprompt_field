//! Clipboard hệ thống: arboard, dự phòng OSC 52 (ví dụ qua SSH), và luôn giữ
//! một bản nội bộ để paste vẫn chạy khi không đọc được clipboard hệ thống.

use std::io::Write;

pub trait Clipboard {
    fn get(&mut self) -> Option<String>;
    fn set(&mut self, text: &str);
}

pub struct SystemClipboard {
    system: Option<arboard::Clipboard>,
    internal: Option<String>,
}

impl SystemClipboard {
    pub fn new() -> Self {
        Self { system: arboard::Clipboard::new().ok(), internal: None }
    }
}

impl Clipboard for SystemClipboard {
    fn get(&mut self) -> Option<String> {
        let system = self.system.as_mut().and_then(|c| c.get_text().ok());
        system.or_else(|| self.internal.clone())
    }

    fn set(&mut self, text: &str) {
        self.internal = Some(text.to_owned());
        let ok = self.system.as_mut().is_some_and(|c| c.set_text(text).is_ok());
        if !ok {
            let mut out = std::io::stdout();
            let _ = write!(out, "\x1b]52;c;{}\x07", base64(text.as_bytes()));
            let _ = out.flush();
        }
    }
}

fn base64(bytes: &[u8]) -> String {
    const TABLE: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";
    let mut out = String::with_capacity(bytes.len().div_ceil(3) * 4);
    for chunk in bytes.chunks(3) {
        let n = chunk.iter().enumerate().fold(0u32, |n, (i, &b)| n | (b as u32) << (16 - 8 * i));
        for i in 0..4 {
            if i <= chunk.len() {
                out.push(TABLE[(n >> (18 - 6 * i) & 63) as usize] as char);
            } else {
                out.push('=');
            }
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::base64;

    #[test]
    fn base64_matches_rfc4648_vectors() {
        let cases = [("", ""), ("f", "Zg=="), ("fo", "Zm8="), ("foo", "Zm9v"), ("foobar", "Zm9vYmFy")];
        for (input, expected) in cases {
            assert_eq!(base64(input.as_bytes()), expected);
        }
    }
}
