# RustPlayer

Windows 本地音乐播放器，支持 FLAC / MP3 / M4A（AAC 与 ALAC）/ AAC / WAV / OGG Vorbis。纯 Rust + Win32 + GDI/GDI+ 全自绘，不依赖 UI 框架、WebView 或运行时。

- 规模：56 个源文件 / 约 1.35 万行 Rust；零运行时依赖（`symphonia` + `cpal` + `winapi` + `native-windows-gui`）
- 窗口：默认 **1200×800**；Win11 用系统圆角边框，Win10 保持系统直角（不自绘圆角）
- 内存：**峰值 < 20MB、常态 ≤ 15MB**（Private Bytes，1200×800 基准）；行封面单独按 40px 解码
- 外观：扁平化——无面板底色、无渐变、无悬浮胶囊；分区只靠留白与 1px 分割线；图标统一用系统图标字体（Win11 `Segoe Fluent Icons` → Win10 `Segoe MDL2 Assets` 自动降级）

## 功能

| 模块 | 能力 |
|---|---|
| 播放 | cpal 输出 + symphonia 解码（按声卡自适应采样率与声道）、无锁环形缓冲（后台播放不爆音）、列表循环 / 单曲循环 / 随机、播放全部、播完自动接下一首、进度拖拽、音量 |
| 曲库 | 多文件夹递归扫描、专辑聚合（同名合并、多位艺术家）、A-Z 悬浮索引（中文按拼音首字母）、歌手列表（默认按歌手排序，可切名字）、搜索 |
| 列表 | 行高 56：序号 + 40px 专辑缩略图 + 歌名 / 歌手 / 专辑 / 时长；悬停满行高、当前曲左侧竖条；右侧 28px 悬浮 A-Z |
| 队列 | 快照语义的播放队列、重启恢复、拖拽重排、单曲移除 / 清空 |
| 歌单 | 自建歌单总览、详情、新建 / 重命名 / 删除、拖拽加入 |
| 界面 | 深浅两色（顶栏切换）、沉浸页（模糊封面 + LRC 歌词滚动）、贴底播放栏（进度时间仅在拖拽时以悬浮卡片显示）、图标键悬浮提示、右键菜单、多选批量条、6px 滚动条 |
| 系统集成 | 通知区域图标（左键恢复、右键菜单、悬浮显示当前曲目）、媒体键、**关闭默认隐藏到托盘并继续播放** |
| 设置 | 扫描音乐（添加 / 重扫 / 取消）、关闭行为 |

## 构建与运行

```bash
cargo build --release
cargo run --release
```

需要 Windows 10 1809 及以上、Rust stable。`cargo test` 有 35 项单测（布局几何、音频环与下混、扫描完整性、节拍分类、主题合成等；`pinyin.rs` / `lyrics.rs` 暂无单测）。

## 使用

| 操作 | 效果 |
|---|---|
| 双击歌曲行 / 单击播放钮 | 播放 |
| 右键歌曲行 | 播放、下一首播放、复制标题 |
| 单击底栏左侧封面 | 进入 / 退出沉浸页 |
| 点底栏右侧喇叭 | 静音 / 恢复；旁边的横向音量轨可直接拖动 |
| 点底栏右侧列表键 | 播放队列弹窗（点窗外或 Esc 收起） |
| 拖动底栏进度线 | seek（松手生效）；按住时悬浮卡片显示当前 / 总时长 |
| 悬浮图标键 | 显示功能说明；平时隐藏 |
| 顶栏搜索框 | 输入即过滤（歌曲 / 歌手 / 专辑） |
| Esc | 关弹层 / 取消搜索 / 退出沉浸 |
| 滚轮 | 滚动当前列表（立即到位） |
| 点「最小化」 | 隐藏到通知区域（托盘不可用时退化为最小化到任务栏） |
| 点「关闭」 | 默认隐藏到通知区域并继续播放；设置可改为每次询问 / 直接退出 |

## 配置

配置在 `%APPDATA%\RustPlayer\config.json`（首次运行自动创建）。

| 键 | 说明 |
|---|---|
| `dark` | `true` 深色、`false` 浅色 |
| `volume` | 0.0–1.0 |
| `play_mode` | `loop` / `single` / `shuffle` |
| `close_action` | `0` 每次询问、`1` 最小化到通知区域（默认）、`2` 直接退出 |
| `folders` / `folders_open` | 扫描目录与侧栏折叠状态 |
| `playlists` | 自建歌单 |
| `queue` / `queue_ms` | 播放队列与恢复位置 |
| `window` | 窗口位置与大小 |

曲库缓存在 `%APPDATA%\RustPlayer\scan.bin`，封面缩略图在同目录缓存；删除后下次启动会重扫。

## 目录

```
src/main.rs        入口：窗口创建、事件分派
src/platform.rs    Win32 绑定（DWM / DPI / 节流 / 图标）
src/window_proc.rs 主窗口与画布两个 WNDPROC
src/search_edit.rs 原生 EDIT 搜索框 + 它的静态状态
src/event/         输入事件（click / press / motion / keys）
src/state/         数据模型、曲库规则、视图状态、缓存
src/app.rs         扫描编排、播放控制
src/audio/         音频引擎（Shared / conv / decoder / output）
src/audio_ring.rs  SPSC 无锁环
src/ticker.rs      事件驱动重绘节拍
src/render/        绘制（gfx / cover / elevate）
src/ui/            命中与各面板绘制（沿用 ui::ids / ui::icons 两张表）
```

开发规范、分层约束、验收清单见 [AGENTS.md](AGENTS.md)；任务与路线见 [TODO.md](TODO.md)。
