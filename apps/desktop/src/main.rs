#![cfg_attr(target_os = "windows", windows_subsystem = "windows")]

mod gui;
mod image_preview;
mod preview;

use std::ffi::OsString;
use std::process::ExitCode;

fn main() -> ExitCode {
    let args: Vec<OsString> = std::env::args_os().skip(1).collect();
    match args.as_slice() {
        [] => match gui::open() {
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
        },
        [arg] if arg == "--version" || arg == "-V" => {
            println!("Converting {}", env!("CARGO_PKG_VERSION"));
            ExitCode::SUCCESS
        }
        [arg] if arg == "--help" || arg == "-h" => {
            println!(
                "Converting {}\n用法：converting [--version|--help]\n无参数启动图形界面，支持音频与视频格式转换。",
                env!("CARGO_PKG_VERSION")
            );
            ExitCode::SUCCESS
        }
        _ => {
            eprintln!("用法：converting [--version|--help]");
            ExitCode::FAILURE
        }
    }
}
