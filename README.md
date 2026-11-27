# RustPlayer

Windows 本地无损音乐播放器。纯 Rust + Win32 + GDI+ 全自绘，不依赖任何 UI 框架或 WebView——
窗口边框、列表、滚动条、圆角封面、模糊背景、歌词滚动全部是手写绘制代码。

- 版本：**0.0.1**（开发中，未发布；版本号由维护者手动决定，请勿自行修改）
- 平台：Windows 10 / 11（x64）
- 曲库：本地 FLAC（递归扫描），读 Vorbis Comment 与内嵌封面
- 规模：18 个源文件 / 约 6800 行 Rust

## 功能

| 分类 | 已实现 |
|---|---|
| 曲库 | 多文件夹递归扫描（`.flac`）、按父目录分组、文件夹筛选、重新扫描 |
| 浏览 | 列表 / 宫格两种布局、专辑聚合（同名专辑合并、"多位艺术家"）、A-Z 索引栏 |
| 播放 | cpal 输出 + symphonia 解码、顺序 / 随机（洗牌队列，上一首下一首按队列走）、播放全部 |
| 界面 | 无边框自绘窗口、深/浅色主题、沉浸页（模糊封面 + LRC 歌词）、悬浮底栏 |
| 检索 | 全局搜索，300 ms 防抖，跨文件夹 |
| 个人 | 红心收藏（路径持久化）、最近播放、定位当前播放 |
| 状态 | 窗口位置/大小/最大化、音量、主题、视图模式、文件夹折叠、曲库文件夹全部落盘 |

## 构建与运行

```bash
# 曲库来自配置里的文件夹；也可以把目录当参数传进来（会写回配置）
cargo run --release
cargo run --release -- "D:\Music\某文件夹"
```

只有一个二进制目标（`default-run = "RustPlayer"`），`cargo run` 不会有歧义。
图标由 `build.rs` + `winresource` 编进 PE 资源段。

依赖（刻意保持极少）：

| crate | 用途 |
|---|---|
| `symphonia`（仅 `flac` feature） | FLAC 解封装 / 解码 |
| `cpal` | WASAPI 音频输出 |
| `native-windows-gui`（仅 `extern-canvas`） | 窗口与消息循环，绘制不用它 |
| `winapi 0.3` | Win32 / GDI / GDI+ 绑定 |
| `winresource`（build） | 图标资源 |

## 配置

`%APPDATA%\RustPlayer\config.json`，手写解析、原子写入（`.tmp` → rename）、容忍 BOM 与损坏文件：

```json
{
  "dark": true, "volume": 0.8, "maximized": false,
  "window": { "x": 100, "y": 80, "w": 1080, "h": 680 },
  "folders_open": true, "view_mode": "list",
  "folders": ["D:\\Music\\AAA音乐"],
  "liked": ["D:\\Music\\AAA音乐\\某曲.flac"]
}
```

曲库没有数据库，**曲目只来自 `folders` + 命令行参数**，每次启动重新扫描（约 7 GB / 240 首在 1 秒内）。

## 交互速查

| 操作 | 行为 |
|---|---|
| 单击行 | 选中（高亮） |
| 双击行 | 播放 |
| 点封面 | 进入沉浸页（右键/返回退出） |
| 点底栏红心 | 收藏 / 取消收藏 |
| 滚轮 | 滚动当前列表或宫格 |
| A-Z 栏 | 跳到该首字母（中文归 `#`，见待办 P0-9） |
| Esc / Enter | 清空搜索 / 立即应用 |
| 侧栏文件夹 | 筛选曲库；再点一次取消 |
| 右下定位按钮 | 滚到当前播放 |

## 目录结构

```
src/
  main.rs        入口、无边框窗口、三个 WndProc、搜索框子控件、全局静态
  app.rs         扫描、加文件夹、播放控制、跨模块动作
  state.rs       State + 曲库模型 + 视图/排序/队列/搜索/封面缓存
  layout.rs      所有矩形计算（42 个方法），绘制与命中测试共用
  theme.rs       深浅色两套主题常量与颜色助手
  config.rs      配置读写（手写 JSON）
  flac.rs        纯 std 的 FLAC 元数据解析        ← 禁止引入 UI / GDI
  lyrics.rs      LRC 解析                          ← 禁止引入 UI / GDI
  audio.rs       cpal + symphonia 播放线程         ← 禁止引入 UI / GDI
  render/
    mod.rs       整帧合成、脏矩形面板重绘
    gfx.rs       GDI+ 绑定、字体、文本、图标、封面绘制
    cover.rs     封面解码线程与缓存
  ui/
    mod.rs       Hit 结构与命中测试协调器
    top_bar.rs   标题条、搜索框、窗口按钮
    sidebar.rs   导航、文件夹、设置入口
    content.rs   主内容区：表头、列表、宫格、搜索、设置、A-Z、滚动条
    player_bar.rs 底栏（静态部分缓存 + 实时进度）
    immersive.rs  沉浸页：模糊背景、歌词
docs/
  ARCHITECTURE.md   架构与关键机制
  BACKLOG.md        待修问题与路线图
  AGENT_HANDOFF.md  交接文档（新会话从这里开始）
```

## 文档

- 改代码之前：**[docs/AGENT_HANDOFF.md](docs/AGENT_HANDOFF.md)**（铁律、当前状态、怎么验证）
- 想知道绘制/线程/布局怎么跑：**[docs/ARCHITECTURE.md](docs/ARCHITECTURE.md)**
- 想知道还要修什么：**[docs/BACKLOG.md](docs/BACKLOG.md)**

## 状态

能编译、能播放、界面完成度高，但仍有 9 个已知交互缺陷（表头重叠、宫格误用专辑数据、浅色字体发虚等），
全部记录在 `docs/BACKLOG.md` 的 P0 清单里。0.0.1 之前不对外发布。
