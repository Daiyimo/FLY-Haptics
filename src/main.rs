#![windows_subsystem = "windows"]

use clap::Parser;
use fly_haptics::{app, cli::Cli, platform};

fn main() {
    platform::enable_dpi_awareness();
    let cli = match Cli::try_parse() {
        Ok(cli) => cli,
        Err(error) => {
            platform::show_launch_error(&error.to_string());
            return;
        }
    };
    if cli.ds_test_target {
        platform::run_ds_test_window();
        return;
    }
    if let Err(error) = cli.validate() {
        platform::show_launch_error(&error.to_string());
        return;
    }
    let runtime = tokio::runtime::Builder::new_multi_thread()
        .enable_all()
        .build()
        .expect("创建 Tokio 运行时失败");
    if let Err(error) = runtime.block_on(app::run(cli)) {
        platform::show_launch_error(&error.to_string());
    }
}
