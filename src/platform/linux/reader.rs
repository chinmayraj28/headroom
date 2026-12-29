//! Reads the small text files in which the kernel presents its figures.

use std::fmt::{Arguments, Write};
use std::fs::File;
use std::io::{ErrorKind, Read};
use std::str::FromStr;

/// Reads files into one buffer that is used over and over.
pub struct Reader {
    path: String,
    data: Vec<u8>,
}

impl Reader {
    /// Nothing in `/proc` or `/sys` that we want comes near this size.
    const LIMIT: usize = 4 << 20;

    pub fn new() -> Reader {
        Reader { path: String::new(), data: vec![0; 4096] }
    }

    /// The whole file, or `None` if it is missing, off limits or empty.
    pub fn bytes(&mut self, path: Arguments) -> Option<&[u8]> {
        self.path.clear();
        self.path.write_fmt(path).ok()?;
        let mut file = File::open(&self.path).ok()?;
        let mut len = 0;
        loop {
            if len == self.data.len() {
                if len >= Self::LIMIT {
                    break;
                }
                self.data.resize(len * 2, 0);
            }
            match file.read(&mut self.data[len..]) {
                Ok(0) => break,
                Ok(n) => len += n,
                Err(e) if e.kind() == ErrorKind::Interrupted => {}
                Err(_) => return None,
            }
        }
        (len > 0).then(|| &self.data[..len])
    }

    pub fn text(&mut self, path: Arguments) -> Option<&str> {
        str::from_utf8(self.bytes(path)?).ok()
    }

    /// A file that holds a single value.
    pub fn value<T: FromStr>(&mut self, path: Arguments) -> Option<T> {
        self.text(path)?.trim().parse().ok()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reads_whole_files() {
        let mut reader = Reader::new();
        let path = std::env::temp_dir().join(format!("headroom-reader-{}", std::process::id()));
        let contents = "0123456789".repeat(3000);
        std::fs::write(&path, &contents).unwrap();
        assert_eq!(reader.text(format_args!("{}", path.display())), Some(&*contents));
        std::fs::write(&path, " 42\n").unwrap();
        assert_eq!(reader.value(format_args!("{}", path.display())), Some(42));
        std::fs::remove_file(&path).unwrap();
        assert_eq!(reader.text(format_args!("{}", path.display())), None);
    }
}
