//! Incremental reader for append-only JSONL files.
//!
//! Polling-based: each [`Tailer::poll`] stats the file and reads only the new
//! bytes. Handles files that don't exist yet, partial trailing lines, and
//! truncation/replacement (restarts from the beginning).

use std::{
    fs::File,
    io::{self, Read, Seek, SeekFrom},
    path::PathBuf,
};

#[derive(Debug)]
pub struct Tailer {
    path: PathBuf,
    offset: u64,
    partial: Vec<u8>,
    #[cfg(unix)]
    inode: Option<u64>,
}

#[derive(Debug, Default, PartialEq)]
pub struct Poll {
    pub lines: Vec<String>,
    /// The file shrank or was replaced; callers should discard derived state.
    pub reset: bool,
}

impl Tailer {
    pub fn new(path: impl Into<PathBuf>) -> Self {
        Self {
            path: path.into(),
            offset: 0,
            partial: Vec::new(),
            #[cfg(unix)]
            inode: None,
        }
    }

    pub fn poll(&mut self) -> io::Result<Poll> {
        let mut out = Poll::default();
        let meta = match std::fs::metadata(&self.path) {
            Ok(m) => m,
            Err(e) if e.kind() == io::ErrorKind::NotFound => return Ok(out),
            Err(e) => return Err(e),
        };

        #[cfg(unix)]
        {
            use std::os::unix::fs::MetadataExt;
            let ino = meta.ino();
            if self.inode.is_some_and(|old| old != ino) {
                out.reset = true;
            }
            self.inode = Some(ino);
        }
        if meta.len() < self.offset {
            out.reset = true;
        }
        if out.reset {
            self.offset = 0;
            self.partial.clear();
        }
        if meta.len() == self.offset {
            return Ok(out);
        }

        let mut file = File::open(&self.path)?;
        file.seek(SeekFrom::Start(self.offset))?;
        let mut buf = Vec::with_capacity((meta.len() - self.offset) as usize);
        file.read_to_end(&mut buf)?;
        self.offset += buf.len() as u64;

        self.partial.extend_from_slice(&buf);
        if let Some(last_nl) = self.partial.iter().rposition(|&b| b == b'\n') {
            let rest = self.partial.split_off(last_nl + 1);
            let complete = std::mem::replace(&mut self.partial, rest);
            out.lines = complete
                .split(|&b| b == b'\n')
                .filter(|l| !l.is_empty())
                .map(|l| String::from_utf8_lossy(l).into_owned())
                .collect();
        }
        Ok(out)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::Write;
    use std::path::Path;

    /// A scratch directory, removed when the test ends.
    struct Scratch(PathBuf);

    impl Drop for Scratch {
        fn drop(&mut self) {
            let _ = std::fs::remove_dir_all(&self.0);
        }
    }

    fn tmp(name: &str) -> (Scratch, PathBuf) {
        let dir = std::env::temp_dir().join(format!(
            "agent-monitor-tail-{}-{}",
            std::process::id(),
            name
        ));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let file = dir.join("f.jsonl");
        (Scratch(dir), file)
    }

    fn append(p: &Path, s: &str) {
        let mut f = std::fs::OpenOptions::new()
            .create(true)
            .append(true)
            .open(p)
            .unwrap();
        f.write_all(s.as_bytes()).unwrap();
    }

    #[test]
    fn missing_file_is_empty_then_appears() {
        let (_dir, p) = tmp("missing");
        let mut t = Tailer::new(&p);
        assert_eq!(t.poll().unwrap(), Poll::default());
        append(&p, "a\n");
        assert_eq!(t.poll().unwrap().lines, vec!["a"]);
    }

    #[test]
    fn holds_partial_lines_until_complete() {
        let (_dir, p) = tmp("partial");
        let mut t = Tailer::new(&p);
        append(&p, "one\ntw");
        assert_eq!(t.poll().unwrap().lines, vec!["one"]);
        assert!(t.poll().unwrap().lines.is_empty());
        append(&p, "o\nthree\n");
        assert_eq!(t.poll().unwrap().lines, vec!["two", "three"]);
    }

    #[test]
    fn truncation_resets() {
        let (_dir, p) = tmp("trunc");
        let mut t = Tailer::new(&p);
        append(&p, "aaaa\nbbbb\n");
        t.poll().unwrap();
        std::fs::write(&p, "c\n").unwrap();
        let poll = t.poll().unwrap();
        assert!(poll.reset);
        assert_eq!(poll.lines, vec!["c"]);
    }
}
