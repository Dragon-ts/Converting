use std::io::{self, Read, Write};
use std::sync::{
    Arc,
    atomic::{AtomicBool, Ordering},
};

pub struct Capability {
    pub name: &'static str,
    pub input: &'static str,
    pub output: &'static str,
}

/// 顺序流接口。模块专用参数由具体转换器持有。
pub trait Converter {
    fn capability(&self) -> Capability;
    fn convert(
        &self,
        input: &mut dyn Read,
        output: &mut dyn Write,
        task: &mut Task,
    ) -> io::Result<()>;
}

#[derive(Clone, Default)]
pub struct Cancellation(Arc<AtomicBool>);

impl Cancellation {
    pub fn cancel(&self) {
        self.0.store(true, Ordering::Relaxed);
    }
}

pub struct Task<'a> {
    pub cancellation: Cancellation,
    pub progress: &'a mut dyn FnMut(u64),
}

impl Task<'_> {
    pub fn checkpoint(&self) -> io::Result<()> {
        if self.cancellation.0.load(Ordering::Relaxed) {
            return Err(io::Error::new(io::ErrorKind::Interrupted, "任务已取消"));
        }
        Ok(())
    }

    pub fn run(
        &mut self,
        converter: &dyn Converter,
        input: &mut dyn Read,
        output: &mut dyn Write,
    ) -> io::Result<()> {
        self.checkpoint()?;
        converter.convert(input, output, self)?;
        output.flush()?;
        self.checkpoint()
    }
}
