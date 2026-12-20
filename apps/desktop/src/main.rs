#![cfg_attr(target_os = "windows", windows_subsystem = "windows")]

mod gui;

use converting_core::{Converter, Task};
use converting_platform::local_files;
use converting_text::NormalizeLf;
use converting_ui::{Progress, conversion_label};
use std::{env, io, path::PathBuf, process::ExitCode};

fn main() -> ExitCode {
    let args: Vec<PathBuf> = env::args_os().skip(1).map(PathBuf::from).collect();
    if args.is_empty() {
        return match gui::open() {
            Ok(()) => ExitCode::SUCCESS,
            Err(err) => {
                eprintln!("{err}");
                rfd::MessageDialog::new()
                    .set_title("Converting")
                    .set_description(err.to_string())
                    .set_level(rfd::MessageLevel::Error)
                    .show();
                ExitCode::FAILURE
            }
        };
    }
    println!(
        "Converting {} · {}",
        env!("CARGO_PKG_VERSION"),
        conversion_label(&NormalizeLf.capability())
    );
    let [source, destination] = args.as_slice() else {
        println!("用法：converting <输入文件> <新输出文件>");
        return ExitCode::FAILURE;
    };
    let mut progress = Progress {
        total: source.metadata().ok().map(|m| m.len()),
        processed: 0,
    };
    let result = local_files(source, destination, |input, output| {
        Task {
            cancellation: Default::default(),
            progress: &mut |n| progress.processed = n,
        }
        .run(&NormalizeLf, input, output)
    });
    match result {
        Ok(()) => {
            println!("完成：{}", progress.label());
            ExitCode::SUCCESS
        }
        Err(err) => {
            if err.kind() == io::ErrorKind::AlreadyExists {
                eprintln!("文件冲突，请使用新文件名");
            } else {
                eprintln!("转换失败：{err}");
            }
            ExitCode::FAILURE
        }
    }
}
