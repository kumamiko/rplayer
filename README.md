<div align="center">

# RPlayer

用键盘选歌，用滚轮翻歌词。在终端里听自己的本地音乐。

**Windows · macOS · Linux** &nbsp; / &nbsp; Rust &nbsp; / &nbsp; [MIT](LICENSE)

[开始播放](#开始播放) · [专注模式](#专注模式) · [常用快捷键](#常用快捷键) · [从源码构建](#从源码构建)

</div>

![RPlayer 曲库界面，左侧为歌曲列表，右侧为专辑封面和同步歌词，底部为播放控制](docs/images/library.png)

## 开始播放

1. 在仓库的 **Releases** 页面下载对应平台的压缩包并解压。常见的 Intel / AMD 64 位 Windows 电脑选 `x86_64-pc-windows-msvc.zip` 结尾的文件。
2. Windows 双击 `rplayer.exe`，macOS 和 Linux 在解压目录的终端运行 `./rplayer`。
3. 按 `o` 输入音乐文件夹路径，回车确认。用方向键选歌，按 `Enter` 播放。

Windows 也可以把歌曲或整个文件夹拖到 `rplayer.exe` 上。

- **搜歌**　按 `/` 输入歌名、歌手或拼音首字母。比如输入 `yhdf` 就能找到「雨后的风」。
- **插播**　右键单击歌曲，或选中后按 `a`，让它排到下一首。正在听的歌会继续播放。
- **收藏**　点歌曲旁的星标，按 `b` 就能一起浏览不同文件夹里的收藏。

## 专注模式

播放时按 `v`，只留下封面和歌词。按 `Esc` 回到曲库。

![RPlayer 专注模式，左侧为日落灯塔封面，右侧为中日双语歌词](docs/images/focus.png)

把带时间戳的同名 `.lrc` 文件放在歌曲旁边，例如 `薄暮海岸.flac` 和 `薄暮海岸.lrc`。

想回看上一句？在歌词区滚动鼠标即可，播放进度不变。停滚 **5 秒**后，歌词会自动跟上音乐。想重听某一句，直接点击原文或译文。

## 常用快捷键

| 按键 | 操作 | 按键 | 操作 |
| --- | --- | --- | --- |
| `Space` | 暂停或继续 | `n` / `p` | 下一首 / 上一首 |
| `j` / `k` | 向下 / 向上选歌 | `h` / `l` | 后退 / 前进 5 秒 |
| `+` / `-` | 调节音量 | `r` | 切换播放模式 |
| `s` | 收藏或取消收藏 | `Tab` | 切换曲库、队列、歌词、收藏 |
| `i` | 展开或收起详情 | `E` | 切换歌词效果 |
| `?` | 查看全部快捷键 | `q` | 保存并退出 |

## 从源码构建

安装 Rust 稳定版。在 Debian / Ubuntu 上先运行 `sudo apt install libasound2-dev pkg-config`，然后在项目根目录执行：

```sh
cargo build --release --locked
```

编译产物位于 `target/release/`。Windows 用户也可以运行 `build-windows.cmd`。

---

[使用说明](使用说明.txt) · [功能与版本记录](DETAILS.md) · [测试记录](TESTING.md) · [第三方许可](THIRD-PARTY-NOTICES.txt)

本项目基于 [kumamiko/rplayer @ 4893c1e](https://github.com/kumamiko/rplayer/tree/4893c1e5515d75ee69daf212dce1bb8b1a53383e) 独立维护，沿用 MIT 许可。截图取自 0.2.9 的终端输出，曲库和歌词为演示数据。
