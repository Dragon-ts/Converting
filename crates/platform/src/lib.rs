use std::fs::{self, File};
use std::io::{self, BufWriter, Read, Write};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};

struct Temporary(PathBuf);
impl Drop for Temporary {
    fn drop(&mut self) {
        let _ = fs::remove_file(&self.0);
    }
}

/// 只发布完整输出。文件系统不支持硬链接时返回错误，不降级为覆盖写入。
pub fn local_files(
    source: &Path,
    destination: &Path,
    convert: impl FnOnce(&mut dyn Read, &mut dyn Write) -> io::Result<()>,
) -> io::Result<()> {
    static NEXT: AtomicU64 = AtomicU64::new(0);
    let mut input = File::open(source)?;
    let path = destination.with_file_name(format!(
        ".converting-{}-{}.tmp",
        std::process::id(),
        NEXT.fetch_add(1, Ordering::Relaxed)
    ));
    let file = File::create_new(&path)?;
    let temp = Temporary(path);
    let mut output = BufWriter::new(file);
    convert(&mut input, &mut output)?;
    output.flush()?;
    drop(output);
    fs::hard_link(&temp.0, destination)
}
