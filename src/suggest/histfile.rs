//! Đọc file history của zsh thành danh sách lệnh (cũ trước, mới sau).

/// Byte đánh dấu "metafied": byte kế tiếp đã bị XOR với 0x20.
const META: u8 = 0x83;

pub fn parse(bytes: &[u8]) -> Vec<String> {
    let text = String::from_utf8_lossy(&unmetafy(bytes)).into_owned();
    let mut commands = Vec::new();
    let mut current = String::new();
    for line in text.lines() {
        let line = if current.is_empty() { strip_extended(line) } else { line };
        // zsh ghi xuống dòng bên trong lệnh thành `\` ở cuối dòng.
        if let Some(head) = line.strip_suffix('\\') {
            current.push_str(head);
            current.push('\n');
            continue;
        }
        current.push_str(line);
        if !current.trim().is_empty() {
            commands.push(std::mem::take(&mut current));
        }
        current.clear();
    }
    commands
}

fn unmetafy(bytes: &[u8]) -> Vec<u8> {
    let mut out = Vec::with_capacity(bytes.len());
    let mut iter = bytes.iter();
    while let Some(&b) = iter.next() {
        if b == META {
            if let Some(&next) = iter.next() {
                out.push(next ^ 0x20);
            }
        } else {
            out.push(b);
        }
    }
    out
}

/// Bỏ tiền tố `: <thời điểm>:<thời lượng>;` của EXTENDED_HISTORY.
fn strip_extended(line: &str) -> &str {
    let Some(rest) = line.strip_prefix(": ") else { return line };
    let Some((meta, cmd)) = rest.split_once(';') else { return line };
    let is_meta = meta.split_once(':').is_some_and(|(ts, dur)| {
        !ts.is_empty() && ts.bytes().all(|b| b.is_ascii_digit()) && dur.bytes().all(|b| b.is_ascii_digit())
    });
    if is_meta { cmd } else { line }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Mã hoá giống zsh: byte 0x83..=0xa2 (và 0x00) được metafy.
    fn metafy(s: &str) -> Vec<u8> {
        let mut out = Vec::new();
        for &b in s.as_bytes() {
            if b == 0 || (0x83..=0xa2).contains(&b) {
                out.extend([META, b ^ 0x20]);
            } else {
                out.push(b);
            }
        }
        out
    }

    #[test]
    fn plain_lines() {
        assert_eq!(parse(b"ls\ngit status\n"), ["ls", "git status"]);
    }

    #[test]
    fn extended_history_prefix_is_removed() {
        assert_eq!(parse(b": 1700000000:0;cargo test\n: 1700000001:12;ls\n"), ["cargo test", "ls"]);
    }

    #[test]
    fn colon_command_is_not_mistaken_for_extended() {
        assert_eq!(parse(b": not;meta\n"), [": not;meta"]);
    }

    #[test]
    fn multiline_command_is_joined() {
        assert_eq!(parse(b"for f in *; do\\\n  echo $f\\\ndone\nls\n"), ["for f in *; do\n  echo $f\ndone", "ls"]);
    }

    #[test]
    fn metafied_vietnamese_is_decoded() {
        let bytes = metafy("echo xin chào thế giới\n");
        assert_ne!(bytes, "echo xin chào thế giới\n".as_bytes()); // thật sự bị metafy
        assert_eq!(parse(&bytes), ["echo xin chào thế giới"]);
    }

    #[test]
    fn blank_lines_are_skipped() {
        assert_eq!(parse(b"\n  \nls\n"), ["ls"]);
    }
}
