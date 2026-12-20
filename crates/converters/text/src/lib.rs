use converting_core::{Capability, Converter, Task};
use std::io::{self, BufRead, BufReader, Read, Write};

pub struct NormalizeLf;

impl Converter for NormalizeLf {
    fn capability(&self) -> Capability {
        Capability {
            name: "统一换行符",
            input: "UTF-8",
            output: "UTF-8 (LF)",
        }
    }

    fn convert(
        &self,
        input: &mut dyn Read,
        output: &mut dyn Write,
        task: &mut Task,
    ) -> io::Result<()> {
        let mut reader = BufReader::new(input);
        let mut line = String::new();
        let mut consumed = 0;
        loop {
            task.checkpoint()?;
            line.clear();
            let n = reader.read_line(&mut line)?;
            if n == 0 {
                return Ok(());
            }
            consumed += n as u64;
            if line.ends_with("\r\n") {
                line.remove(line.len() - 2);
            }
            output.write_all(line.replace('\r', "\n").as_bytes())?;
            (task.progress)(consumed);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn mixed_endings_and_progress() {
        let mut input = &b"a\r\nb\rc\nd"[..];
        let mut out = Vec::new();
        let mut progress = Vec::new();
        Task {
            cancellation: Default::default(),
            progress: &mut |n| progress.push(n),
        }
        .run(&NormalizeLf, &mut input, &mut out)
        .unwrap();
        assert_eq!(out, b"a\nb\nc\nd");
        assert_eq!(progress, [3, 7, 8]);
    }

    #[test]
    fn cancel_between_lines() {
        let token = converting_core::Cancellation::default();
        let mut out = Vec::new();
        let err = Task {
            cancellation: token.clone(),
            progress: &mut |_| token.cancel(),
        }
        .run(&NormalizeLf, &mut &b"a\nb"[..], &mut out)
        .unwrap_err();
        assert_eq!(err.kind(), io::ErrorKind::Interrupted);
        assert_eq!(out, b"a\n");
    }
}
