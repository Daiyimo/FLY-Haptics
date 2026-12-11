use clap::Parser;

use crate::error::{AppResult, Error};
use crate::models::DEFAULT_PORT;

#[derive(Debug, Clone, Parser)]
pub struct Cli {
    #[arg(long, help = "本地控制台端口（默认 18831）")]
    pub port: Option<u16>,

    #[arg(long, help = "首次初始化时使用的 Fusion 3.2 参考包路径")]
    pub reference: Option<String>,

    #[arg(long, help = "应用数据目录")]
    pub data_dir: Option<String>,

    #[arg(long, help = "启动后不打开浏览器")]
    pub no_browser: bool,

    #[arg(long, help = "随 Windows 登录并驻留托盘")]
    pub startup: bool,

    #[arg(long, help = "启动后不显示托盘图标")]
    pub no_tray: bool,

    #[arg(long, help = "启动引擎时禁用手柄访问")]
    pub no_device: bool,

    #[arg(long, hide = true, help = "内部 DS 测试窗口入口")]
    pub ds_test_target: bool,
}

impl Cli {
    pub fn validate(&self) -> AppResult<()> {
        if self.port == Some(0) {
            return Err(Error::message("端口必须在 1 到 65535 之间"));
        }
        Ok(())
    }

    pub fn resolved_port(&self) -> u16 {
        self.port
            .or_else(|| {
                let exe = std::env::current_exe().ok()?;
                let contents =
                    std::fs::read_to_string(exe.with_file_name("FLY-Haptics.ini")).ok()?;
                let mut runtime = false;
                for line in contents
                    .trim_start_matches('\u{feff}')
                    .lines()
                    .map(str::trim)
                {
                    if line.starts_with('[') {
                        runtime = line.eq_ignore_ascii_case("[Runtime]");
                    } else if let Some((key, value)) = line.split_once('=') {
                        if runtime && key.trim().eq_ignore_ascii_case("Port") {
                            return value.trim().parse::<u16>().ok().filter(|port| *port != 0);
                        }
                    }
                }
                None
            })
            .unwrap_or(DEFAULT_PORT)
    }
}
