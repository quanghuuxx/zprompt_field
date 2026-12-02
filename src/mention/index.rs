//! Danh sách file/thư mục trong cwd, duyệt ở thread nền khi được yêu cầu.

use std::path::PathBuf;
use std::sync::mpsc::{self, Receiver, Sender, TryRecvError};
use std::thread;

use ignore::WalkBuilder;

/// Nguồn đường dẫn cho popup `@`. Thư mục có `/` ở cuối.
pub trait FileIndex {
    /// Bắt đầu duyệt (gọi nhiều lần cũng chỉ duyệt một lần).
    fn start(&mut self);
    /// Nhận thêm kết quả; `true` nếu có mục mới.
    fn poll(&mut self) -> bool;
    fn entries(&self) -> &[String];
    /// Đã bắt đầu và chưa duyệt xong.
    fn is_scanning(&self) -> bool;
}

const LIMIT: usize = 50_000;
const BATCH: usize = 512;

pub struct CwdIndex {
    root: PathBuf,
    rx: Option<Receiver<Vec<String>>>,
    entries: Vec<String>,
    done: bool,
}

impl CwdIndex {
    pub fn new(root: PathBuf) -> Self {
        Self { root, rx: None, entries: Vec::new(), done: false }
    }
}

impl FileIndex for CwdIndex {
    fn start(&mut self) {
        if self.rx.is_some() {
            return;
        }
        let (tx, rx) = mpsc::channel();
        let root = self.root.clone();
        thread::spawn(move || walk(root, tx));
        self.rx = Some(rx);
    }

    fn poll(&mut self) -> bool {
        let Some(rx) = &self.rx else { return false };
        let mut changed = false;
        loop {
            match rx.try_recv() {
                Ok(batch) => {
                    self.entries.extend(batch);
                    changed = true;
                }
                Err(TryRecvError::Empty) => break,
                Err(TryRecvError::Disconnected) => {
                    self.done = true;
                    break;
                }
            }
        }
        changed
    }

    fn entries(&self) -> &[String] {
        &self.entries
    }

    fn is_scanning(&self) -> bool {
        self.rx.is_some() && !self.done
    }
}

/// Index cố định cho test: có sẵn mọi mục ngay khi start.
#[cfg(test)]
#[derive(Default)]
pub struct StaticIndex {
    pub entries: Vec<String>,
    pub started: bool,
}

#[cfg(test)]
impl StaticIndex {
    pub fn new(entries: &[&str]) -> Self {
        Self { entries: entries.iter().map(|s| s.to_string()).collect(), started: false }
    }
}

#[cfg(test)]
impl FileIndex for StaticIndex {
    fn start(&mut self) {
        self.started = true;
    }
    fn poll(&mut self) -> bool {
        false
    }
    fn entries(&self) -> &[String] {
        if self.started { &self.entries } else { &[] }
    }
    fn is_scanning(&self) -> bool {
        false
    }
}

fn walk(root: PathBuf, tx: Sender<Vec<String>>) {
    let walker = WalkBuilder::new(&root)
        .hidden(false) // dotfile như .env vẫn hay được dùng trong lệnh
        .filter_entry(|e| e.file_name() != ".git")
        .build();
    let mut batch = Vec::with_capacity(BATCH);
    let mut total = 0;
    // Lỗi quyền truy cập, symlink vòng... được bỏ qua.
    for entry in walker.flatten() {
        let Ok(rel) = entry.path().strip_prefix(&root) else { continue };
        let Some(rel) = rel.to_str().filter(|s| !s.is_empty()) else { continue };
        let mut path = rel.to_owned();
        if entry.file_type().is_some_and(|t| t.is_dir()) {
            path.push('/');
        }
        batch.push(path);
        total += 1;
        if batch.len() == BATCH && tx.send(std::mem::take(&mut batch)).is_err() {
            return;
        }
        if total >= LIMIT {
            break;
        }
    }
    let _ = tx.send(batch);
}

#[cfg(test)]
mod tests {
    use std::fs;
    use std::time::{Duration, Instant};

    use super::*;

    #[test]
    fn walks_tree_respecting_gitignore() {
        let dir = std::env::temp_dir().join(format!("zpf-index-{}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(dir.join("src")).unwrap();
        fs::create_dir_all(dir.join(".git")).unwrap();
        fs::create_dir_all(dir.join("target")).unwrap();
        fs::write(dir.join("src/main.rs"), "").unwrap();
        fs::write(dir.join(".env"), "").unwrap();
        fs::write(dir.join("target/out"), "").unwrap();
        fs::write(dir.join(".gitignore"), "target/\n").unwrap();

        let mut index = CwdIndex::new(dir.clone());
        assert!(!index.is_scanning()); // chưa start thì chưa duyệt
        index.start();
        let deadline = Instant::now() + Duration::from_secs(5);
        while index.is_scanning() && Instant::now() < deadline {
            index.poll();
            thread::sleep(Duration::from_millis(5));
        }
        let mut got = index.entries().to_vec();
        got.sort();
        fs::remove_dir_all(&dir).unwrap();
        assert_eq!(got, [".env", ".gitignore", "src/", "src/main.rs"]);
    }
}
