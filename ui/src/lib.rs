use converting_core::Capability;

#[derive(Default)]
pub struct Progress {
    pub processed: u64,
    pub total: Option<u64>,
}

impl Progress {
    pub fn label(&self) -> String {
        match self.total {
            Some(total) => format!("{} / {total} 字节", self.processed),
            None => format!("{} 字节", self.processed),
        }
    }
}

pub fn conversion_label(info: &Capability) -> String {
    format!("{}：{} → {}", info.name, info.input, info.output)
}
