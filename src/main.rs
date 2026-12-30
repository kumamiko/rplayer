mod app;
mod audio;
mod config;
mod input;
mod lyrics;
mod ui;

use anyhow::{ensure, Result};
use app::{normal, App};
use clap::Parser;
use crossterm::{
    cursor::{Hide, Show},
    event::{DisableBracketedPaste, DisableMouseCapture, EnableBracketedPaste, EnableMouseCapture},
    execute,
    terminal::{self, EnterAlternateScreen, LeaveAlternateScreen},
};
use std::{
    io::stdout,
    panic,
    path::{Path, PathBuf},
};

/// RPlayer   本地音乐播放器
#[derive(Parser, Debug)]
#[command(version, about)]
struct Args {
    /// 指定音乐目录
    #[arg(short = 'd', long = "dir", conflicts_with = "path")]
    music_dir: Option<PathBuf>,
    /// 打开音乐目录或直接播放文件
    path: Option<PathBuf>,
    /// 关闭鼠标操作，便于复制终端文字
    #[arg(long)]
    no_mouse: bool,
}

struct Restore;
fn restore() {
    let _ = execute!(
        stdout(),
        DisableMouseCapture,
        DisableBracketedPaste,
        Show,
        LeaveAlternateScreen
    );
    let _ = terminal::disable_raw_mode();
}
impl Drop for Restore {
    fn drop(&mut self) {
        restore()
    }
}
fn main() -> Result<()> {
    let args = Args::parse();
    let mut root = None;
    let mut file = None;
    if let Some(p) = args.music_dir {
        ensure!(p.is_dir(), "无法打开目录 {}", p.display());
        root = Some(normal(&p));
    } else if let Some(p) = args.path {
        ensure!(p.is_file() || p.is_dir(), "无法打开 {}", p.display());
        if p.is_file() {
            let location = normal(&p);
            root = Path::new(&location).parent().map(normal);
            file = Some(location);
        } else {
            root = Some(normal(&p))
        }
    }
    let mut player = App::new(root, file, args.no_mouse)?;
    let original_hook = panic::take_hook();
    let ui_thread = std::thread::current().id();
    panic::set_hook(Box::new(move |info| {
        if std::thread::current().id() == ui_thread {
            restore()
        }
        original_hook(info);
    }));
    terminal::enable_raw_mode()?;
    let _guard = Restore;
    execute!(stdout(), EnterAlternateScreen, Hide)?;
    let _ = execute!(stdout(), EnableBracketedPaste);
    if player.mouse && execute!(stdout(), EnableMouseCapture).is_err() {
        player.mouse = false
    }
    player.run()
}
