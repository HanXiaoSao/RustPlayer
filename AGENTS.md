# RustPlayer 开发规范

> 本仓库唯一的开发规范。`README.md` 面向使用者，本文 §13 做设计稿还原的任务跟踪；两者冲突以本文为准。
> 版本 `0.1.0`（未发布）。Windows 本地音乐播放器，Rust + Win32 + GDI/GDI+ 全自绘，零 UI 框架。
> 设计稿：`rustplayer-UI/modern-mainstream.html`（1200×800 基准，深色默认，紫青渐变强调色）。

---

## 0. 项目现状

- **规模**：60 个源文件 / 约 1.79 万行 Rust；运行时 UI 依赖为零（仅 `symphonia` + `cpal` + `winapi` + `native-windows-gui` + 维护者同意的 `pinyin` 搜索串依赖）。
- **外观**：现代主流风格 —— 深/浅/跟随系统主题 + 5 组可选强调色、圆角卡片、渐变 Hero、真实封面全链路（按表面色盖遮罩环去锯齿）、侧栏贯穿全高；正文用微软雅黑，图标使用 Windows 系统图标字体（`Segoe Fluent Icons` → `Segoe MDL2 Assets` 回退，灰度抗锯齿），不再手写矢量坐标。
- **分辨率**：默认 1200×800；侧栏宽 `clamp(180, 20%, 244)`，1200 宽时为 240；Win11 系统圆角（可关）、Win10 系统直角；窗口保留 captioned thick frame 以启用 DWM 系统阴影（`WM_NCACTIVATE` / `WM_NCPAINT` 交回 `DefWindowProc`），客户区最外层再自绘 1px `line-2` 外框跟随系统圆角（不设 `DWMWA_BORDER_COLOR`）。
- **界面**：侧栏（发现 4 项 + 可折叠歌单 + 可折叠文件夹）、顶栏（左返回/前进、搜索框、右侧主题/设置/最小化/最大化/关闭）、首页（问候 + Hero + 全部歌曲）、全部歌曲、歌手（网格/列表 + 筛选/排序）、专辑（网格/列表 + 筛选/排序）、歌手详情、专辑详情、播放队列整页 + 右下小窗、歌单总览/详情/添加页、搜索、设置 5 分页、沉浸页；另有右键菜单、多选条、关闭确认框、歌单删除确认框、悬浮提示、Toast / OSD。
- **播放**：FLAC / MP3 / M4A（AAC + ALAC）/ AAC / WAV / OGG Vorbis；按声卡自适应采样率与声道；SPSC 无锁环；播完自动续播；拖拽 seek；切歌淡入淡出；输出设备与缓冲切换；逐行 LRC + 内嵌歌词（原文 / 双语 / 翻译）；按曲目断点续播；全局快捷键。
- **质量现状**：`cargo check` 0 error 0 warning、`cargo clippy -- -D warnings` 0 warning、`cargo test` 61 项全绿。**GUI 未做完整实机验收**（判定口径见 §8）。
- **禁区**：不动 `.workbuddy/`、`target/`、`test_flac100/`；不改版本号；不新增依赖（除非维护者明确同意）。
- **最高优先级操作纪律**：**禁止用 PowerShell 写入任何代码 / 文档 / 配置**（中文极易乱码）。所有文件改动只用 `apply_patch` / `edit` / `write`；PowerShell 仅用于 `cargo` 验证、统计行数、读环境变量。

---

## 1. 铁律（违反一次即驳回）

| # | 规则 | 说明 |
|---|---|---|
| 1 | 构建与运行分工 | Agent 自跑 `cargo check` / `clippy` / `test` / `build --release`；需要看真实窗口的实机验收由维护者做。每次回传真实输出尾部与退出码 |
| 2 | 不改版本号 | `Cargo.toml` / `Cargo.lock` 的 `version`、任何 tag |
| 3 | 纯模块零 UI | `audio/` 只允许 std / cpal / symphonia；`audio_ring.rs` / `ticker.rs` / `lyrics.rs` 只允许 std；`scan.rs` / `scan_cache.rs` / `flac.rs` 只允许 std + 元数据，禁止 `use crate::ui / render / winapi` |
| 4 | 不顺手重构 | 只改与任务直接相关的行；大规模重构需明确授权 |
| 5 | 不动禁区 | `.workbuddy/`、`target/`、`test_flac100/` |
| 6 | 内存与性能有硬指标 | 1200×800 下峰值 < 20MB、常态 ≤ 15MB（Private Bytes）；解码 / 音频回调里不做 IO、不分配、不等锁 |
| 7 | 禁 PowerShell 写文件 | 见 §0；中文文件尤其危险 |
| 8 | 验证未通过不得声称完成 | 连续两轮失败暂停并输出分析 |
| 9 | 同一功能只有一套实现 | 颜色只在 `theme.rs`，几何只在 `layout.rs`，行绘制只在 `ui/list.rs`，控件只在 `ui/widgets.rs`，滚轮/命中滚动上限只在 `ui/content.rs::scroll_max`（绘制与它同公式） |

---

## 2. 设计系统（唯一来源）

### 2.1 设计令牌 `src/theme.rs`

深/浅各一套，语义字段：

| 字段 | 用途 |
|---|---|
| `bg` | 整窗底（主区） |
| `side` | 侧栏 / 设置侧栏底 |
| `panel` / `panel2` | 卡片、底栏、搜索框 / 分段控件、次级内嵌底 |
| `hover_a` / `active_a` | 悬停 / 选中叠层（ARGB，直接叠在底上） |
| `line_a` / `line2_a` | 1px 分割线 / 强一档描边 |
| `t1` / `t2` / `t3` | 主文字 / 次级文字 / 弱文字（占位、计数、未激活） |
| `accent` / `accent2` | 主色 / 渐变第二端（默认 `#7C5CFF` → `#3EC8C4`） |
| `accent_soft` | 主色的柔和底（选中 chip、开关） |
| `on_accent` | 主色上的文字（白） |
| `scrim` / `scrim_rgb` | 沉浸页压暗；深浅不同 |
| `close_hover` | 关闭键悬停红 |
| `scroll` / `scroll_hot` | 滚动条滑块（空闲 / 悬停），与文字色无关 |
| `ink` | `hov(a)` 叠层墨色（深色叠白、浅色叠黑），用于 dividers / 淡底 |
| `chip_a` | 图标底圈的透明度台阶 |
| `shadow_rgb` / `shadow_a` | 阴影颜色与强度（`elevate.rs` 唯一的阴影来源） |

- 强调色：`theme::ACCENTS` 5 组 `(主色, 副色)`，`theme::set_accent(idx)`，配置项 `accent`（0..4，默认 0）。
- **不要**再写死 `#5B3FD6` / `#7C5CFF` 等颜色；封面占位统一用 `theme::cover_grad(i)`（8 组设计稿渐变）。
- 字号/圆角在 `theme::scale`：圆角 4/6/8/12/14/16；字号 10/11/12/13/14/16/17/20/23/25/34；沉浸页标题 21、歌词 14/17/23；字重 400/500/600/700/800。
- **颜色出口必须分清**：GDI 文字色用 `c_*` / `rgb`（COLORREF）；`draw_icon` 按 GDI+ ARGB（`g_*` / `ga`）接收、内部转 COLORREF，alpha 被忽略；其它 GDI+ 填充/描边必须用 `g_*` / `ga`。把 `c_*` 传给图标会因 alpha=0 而完全看不见；把 ARGB 传给文字会红蓝颠倒。
- **渐变底上的文字**：`SetTextColor` 只取低 24 位，传 `ga(255,白)` 会变成**纯黑**。渐变底（首页 Hero / 详情 Banner）上的文字只能用 `c_on_grad()`（白）与 `c_on_grad_soft(keep)`（白按比例混进渐变中间色），见 §13.1。

### 2.2 几何 `src/layout.rs`（纯函数、无状态）

| 区域 | 规格 |
|---|---|
| 侧栏 | 贯穿全窗；宽 `clamp(180, 20%, 244)`；品牌块左 24 / y=22；「发现」左 26、中心 y=76；导航从 y=92 起，36 高、36 行距，图标中心 +20、文字 +40；歌单折叠头在导航后（箭头 +18、文字 +30，含右侧「＋」新建），6 行容量；文件夹折叠头随歌单显示行数移动 |
| 顶栏 | 64 高；返回 28–58、前进 70–100（30×30 圆形按钮，间距 12）；搜索框左缘 `main_x + 118`、`clamp(100..300)` 宽、34 高、胶囊；右侧 5 键（主题/设置/最小化/最大化/关闭）30×30 间距 4，设置与窗口三键之间 21，最右关闭右缘 = `main 右 - 28` |
| 内容区 | 左右 28、顶 26；页面标题中心在 `view_top + PAD_TOP + 17` |
| 首页 | 问候中心 `home_hello_y`；Hero 高 184、`hero_rect`；章节标题 `home_section_cy`；表头 `home_table_top`；行起点 `home_list_top`；整页滚动上限 `home_max_scroll(rows)` |
| 歌曲表 | 表头 `THEAD_H=32`；行高 `list_row_h()` 随密度 46 / 54 / 64；列宽按设计稿 `36 / 2fr / 1fr / 1fr / 50`、`gap:12`、`padding:0 10`（`cols()` 纯 fr 推导，`COL_IDX/COL_DUR/COL_PAD/COL_GAP`）；行底铺满整行；行首 34px 真实封面（遮罩环）+ 歌名（gap 10），时长右对齐 |
| 网格页 | 标题 `grid_title_y`、引导 `grid_lead_y`、小标题 `grid_sub_y`；内容区 `grid_area_top()`；工具按钮 `grid_tool_btn(0/1)`（网格/列表）、`grid_filter_btn(0..2)`（全部/无损/有封面）；卡片 `grid_cell_w/grid_cell_h/grid_cell`、hover 角标 `grid_badge`、滚动高度 `grid_content_h`；列表态行高 `card_row_h()`（54 / 62 / 72）；`hover_card` / `card_idx` / `card_play` 统一存真实 `artist_groups` / `albums` 下标 |
| 详情页 | Banner `detail_hero()` 200 高；封面 `detail_cover()`（`clamp(110,18vw,176)`）；信息列 `detail_info_x()`；文字锚点 `detail_text_anchors()`；按钮 `detail_btn(0=播放全部 / 1=加入歌单)`；曲目表头 `detail_table_top()`、行起点 `detail_list_top()` |
| 播放栏 | 高 104；左封面 60（真实封面 + 遮罩环）；模式/上一首/播放(46)/下一首 中心在 `play_c` 与 ±63 / −126（`prev_c/next_c/mode_c`）；进度条 `progress()` + 时间锚点 `progress_time_x()`；右侧音量轨 96 + 喇叭/队列/展开 |
| 队列小窗 | 340 宽、贴右下、最高 60%；`queue_rect / queue_list_top`，行高固定 `Layout::queue_row_h()=52` |
| 队列整页 | 行高 `queue_row_h()`（52 / 60 / 68）；列宽按设计稿 `26 / 30 / 38 / 2fr / 1fr / 50 / 26`、`gap:12`、`padding:0 12` → `queue_cols()`；`queue_page_clear_btn / queue_save_btn`，滚动上限走 `content::scroll_max` |
| 歌单页 | 标题按钮 `pl_new_btn / pl_play_all_btn / pl_shuffle_btn / pl_add_btn / pl_rename_btn / pl_done_btn`；页内筛选 `pl_filter_box()`；行高 `pl_row_h()` = `card_row_h()`；删除按钮 `pl_delete_btn(i)` |
| 设置页 | 整窗覆盖；侧栏 ≤220；导航 38 高；内容区左右 `clamp(18,3.5vw,40)`；卡片宽 `min(可用,760)` = `settings_card_w()`；卡片内边距 `CARD_PAD_X=22`；关闭键 right 22 / top 22；控件几何在 `ui/settings.rs` 的 `settings_*_btn` 辅助函数，绘制与命中同源 |
| 沉浸页 | 两栏各半；左上返回 34×34；右上歌词图标 `imm_lyric_mode_btn()`，下拉 `imm_lyric_menu()/imm_lyric_menu_item(0..2)`（原文/双语/翻译）；封面 `imm_cover()`；`imm_title_y/imm_sub_y/imm_ctrl_y/imm_play_c/prev_c/next_c`；进度 `imm_progress()`；歌词列 `imm_lyric_x/w`、歌词区 `imm_lyric_top()`（顶部 140，略高于封面）/`imm_lyric_bottom()`（底部再上收 50 = h-80）/`imm_lyric_mid()`，绘制与命中同源；背景 `ImmBg` 1/4 分辨率、3 次箱式模糊（半径 `clamp(0.07w,6,24)`）+ HALFTONE 放大 |
| 弹层 | `confirm_card`、`ctx_rect/ctx_item`、`sel_bar/sel_btn`、`tip_card/tip_progress_card/tip_vol_card`、`toast_card` |

改几何先改 `layout.rs`，再让绘制与命中共用同一函数；**禁止**在绘制或命中里另写一套坐标。

### 2.3 视图（`state::View`）

`Library`（首页）/ `AllSongs`（完整歌曲页，A-Z、播放全部、定位）/ `Artists` / `Albums` / `Artist(i)` / `Album(i)` / `Playlists` / `Playlist(i)` / `PlaylistAdd(i)` / `Queue` / `Settings` / `Search`（以 `search_query` 叠加，不是 View 变体）。

- `set_view` 维护 `hist_back` / `hist_fwd`（上限 64）；顶栏返回/前进用 `nav_back` / `nav_forward`。
- 离开设置 / 详情页：Esc 或设置右上关闭；设置子页 Esc 先回设置根页。
- `refresh_order` 统一重建 `order / rows / album_order / artists / folders / az / search_hits`。

### 2.4 共用控件与唯一绘制出口

| 组件 / 功能 | 唯一实现 |
|---|---|
| 按钮（渐变主 / 次级 / 图标 / 图上白 / 图上幽灵） | `ui/widgets.rs::button` + `ButtonKind` |
| 工具胶囊（网格/列表切换、默认模式、关闭行为） | `widgets::tool_button` |
| 卡片底 / 描边 | `widgets::card` / `stroke_round` |
| 开关 / 分段 / 进度轨 / 行底 / 播放竖条 / 时长格式 | `widgets::{switch, segmented_group, progress_track, row_bg, playing_bar, fmt_duration}` |
| 封面绘制与去锯齿遮罩环 | `render::gfx::{draw_cover_on, draw_cover_rotated, mask_cover_ring}`（按表面色盖 2px 环；不再画额外半透明暗环） |
| 滑块（音量 / 底栏进度 / 沉浸页进度） | `slider.rs::SliderKind`（轨道几何与命中）+ `event/slider.rs::{on_press, on_move, on_release}` |
| 歌曲表头 | `ui/library.rs::draw_table_header_g` |
| 歌曲行（表、搜索结果、歌单、详情） | `ui/list.rs::track_row`（含真实封面 `TrackRow::cover`） |
| 歌曲行批量绘制（首页 / 表 / 详情 / 歌单） | `ui/library.rs::draw_song_rows` / `draw_song_table` |
| 首页 / 歌手 / 专辑 / 详情 | `ui/library.rs` |
| 页面派发 / A-Z / 空态 / 滚动上限 / 列表命中 | `ui/content.rs`（`draw_main`, `scroll_max`, `hit_*`） |
| 设置 / 设置命中 | `ui/settings.rs`（几何辅助 + `max_scroll` + `hit_settings`） |
| 播放栏 / 队列 / 侧栏 / 顶栏 / 歌单 / 搜索 / 沉浸 / Toast | 各自 `ui/*.rs`（`ui/tip.rs::draw_toast`） |
| 图标 | `render::gfx::draw_icon(icon, g, hdc, cx, cy, size, color)`：系统图标字体 GDI 绘制（`Segoe Fluent Icons` → `Segoe MDL2 Assets` 回退）。`ui/icons.rs` 只存 `Icon` 枚举与主/备码位，**不再手写矢量坐标** |
| 颜色 / 字号 / 圆角 | `theme.rs` |
| 滚动裁剪 / 滚动条 | `ui/scroll.rs` |
| 命中协调顺序 | `ui/mod.rs::hit_test`（确认框 → 右键菜单 → 队列弹窗 → 设置页 → 沉浸页 → 顶栏 → 网格工具 → 底栏/侧栏/内容/A-Z/多选/定位/行） |
| 按钮 id / 图标语义 | `ui/ids.rs` / `ui/icons.rs` |
| 全局快捷键 / 日志 / 拼音搜索串 | `hotkeys.rs` / `log.rs` / `pinyin_search.rs` |

### 2.5 交互约定

- 单击歌曲行选中，双击播放；Ctrl / Shift 多选；歌单详情行尾 X 移除；歌单添加页整行点击加入/移出；歌单删除需确认框确认。
- 首页 Hero：播放/暂停、查看当前专辑；没有当前曲目时播放第一首。
- 顶栏主题键切深浅（写回 `cfg.dark`）；设置页还可切浅/深/跟随系统、5 强调色、界面密度、显示封面/A-Z、窗口圆角、扫描选项、断点续播、自动下一首、淡入淡出、全局快捷键、输出设备与缓冲、默认播放模式、关闭行为、ReplayGain。
- 顶栏搜索是原生 EDIT 子窗口；歌单页筛选是第二个原生 EDIT；点输入框外必须主动失焦；占位文字由 EDIT 自己在 `WM_PAINT` 里叠画（canvas 画的会被子窗口盖住，见 §13.2）。
- 悬浮只重绘受影响面板：内容 / 侧栏 / 底栏 / 顶栏；设置页与沉浸页整窗或整页重绘。
- 滚动条只在溢出时出现；滚轮立即到位；设置页滚动用 `settings::max_scroll`；首页整页滚动命中上限从 `l.main_y` 起算（见 §13.13）。
- 音量轨、底栏进度条、沉浸页进度条共用 `event/slider.rs` 的按下 / 移动 / 松手：`State::drag_slider: Option<SliderKind>`，按下即捕获，移动只更新预览（进度同步 `lrc_idx`），松手才 seek 或把音量落盘；底栏进度弹时间卡片，沉浸页进度不弹卡片并保持旋钮显示；进度显示统一走 `State::progress_secs`。
- 沉浸页右上歌词图标展开下拉菜单（原文 / 双语 / 翻译），点菜单外或 Esc 先收起；点击歌词跳句；音量轨附近滚轮 ±5% 并弹 OSD；Toast 自动收起。

### 2.5.1 图标来源与码位约定

- 图标全部来自 Windows 系统图标字体：Win11 用 `Segoe Fluent Icons`，Win10 用 `Segoe MDL2 Assets`；启动时用 `CreateFontW` → `SelectObject` → `GetTextFaceW` 读回真实族名确认，结果缓存（`OnceLock`），**不能只 CreateFontW 就认为成功**。
- 码位只在 `ui/icons.rs::Icon::glyph()` 登记，使用 Private Use Area（`0xE000`–`0xF8FF`）；每个图标可给一个 `fallback()` 码位。绘制前用 `GetGlyphIndicesW`（`GGI_MARK_NONEXISTING_GLYPHS`）检查字形存在，主码位缺失再试备选，仍缺则不画（不画豆腐块）。
- 图标风格接受与设计稿线性图标不一致：按**语义最近**选系统字形（如 Home=E80F、Setting=E713、Play=E768、Pause=E769、Shuffle=E8B1、RepeatAll=E8EE、RepeatOne=E8ED 等）；具体表见 `ui/icons.rs` 注释，新增/替换码位时以微软文档为准。
- 允许的别名：`Loop`=`RepeatAll`（与 `Playlist` 共用码位的旧 `Queue` 变体已于 2026-12 删除，它从未被构造）。新增别名必须在测试里登记，否则单测会失败。
- 图标颜色传入 GDI+ ARGB（`g_*`/`ga`），由 `draw_icon` 内部转 COLORREF；alpha 会被忽略，需要半透明时调用方先与底色混色。
- 字体：正文为微软雅黑（`CLEARTYPE_QUALITY=5`）；图标字体改为灰度抗锯齿（`ANTIALIASED_QUALITY=4`），避免透明背景上的 ClearType 彩边与毛刺。
- 缺图标字体（精简系统）时图标静默不绘制；这是只用系统字体的代价，不保留第二套矢量实现。
- **禁止**再手写 GDI+ 路径坐标、引入 SVG 渲染器或打包图标字体；新增图标 = 在 `Icon`、`glyph()`、`fallback()`、单测 `ALL` 四处登记。

### 2.6 设置页接线现状

设置页全部开关已接入真实行为（详见 §13.13）：主题跟随系统、启动自动扫描、递归扫描、扫描完成通知、界面密度、显示封面、显示 A-Z、窗口圆角、恢复上次播放位置、自动播放下一首、记住播放模式/音量、切歌淡入淡出、全局快捷键、输出设备与缓冲大小。

唯一只读展示项：音频页「采样率」分段按当前声卡实际采样率高亮，不支持手动指定；设备切换与缓冲大小可点。

---

## 3. 分层与目录

```
src/
  main.rs          入口、线程启动、窗口创建、消息循环、paint 调度、状态初始化
  platform.rs      Win32 绑定（DWM / DPI / 节流 / 图标）
  window_proc.rs   WNDPROC
  search_edit.rs   原生 EDIT 搜索框
  event/           输入（click / press / motion / keys / slider）
  state/           State + 曲库规则 + 缓存 + 视图/滚动/动画状态（唯一权威）
  app.rs           扫描编排、播放控制、封面 want_set
  audio/           音频引擎（纯模块）
  audio_ring.rs    SPSC 无锁环
  ticker.rs        事件驱动重绘
  anim.rs          动效时钟
  layout.rs        全部几何
  slider.rs        滑块轨道几何与命中（音量 / 底栏进度 / 沉浸页进度）
  theme.rs         令牌 / 色板 / 字号 / 圆角 / 封面渐变
  config.rs        手写 JSON + 原子写
  flac.rs          元数据与内嵌封面偏移解析（零 UI）
  lyrics.rs        LRC 与内嵌歌词解析（纯 std）
  pinyin.rs        拼音首字母
  pinyin_search.rs 全拼 / 连写 / 首字母搜索串
  hotkeys.rs       Win32 RegisterHotKey 与录制解析
  log.rs           按天轮转日志（保留 7 天）
  scan.rs / scan_cache.rs  扫描纯函数 / 缓存文件（SCN6）
  render/
    mod.rs         整帧 paint_all / 面板 paint_panels / 外框
    gfx.rs         文本、圆角、圆角渐变、图标转发、剪裁、字体缓存、封面遮罩环
    cover.rs       封面解码线程 + WIC 中心裁切 + 磁盘缩略图
    elevate.rs     阴影
  ui/
    mod.rs hit_test 协调器
    ids.rs / icons.rs
    widgets.rs     共用控件
    list.rs        歌曲行
    library.rs     首页 / 网格 / 详情 / 歌曲表
    content.rs     派发 / 滚动上限 / 命中 / A-Z / 空态
    sidebar.rs / top_bar.rs / player_bar.rs / queue.rs
    playlists.rs / search.rs / settings.rs / immersive.rs
    ctx.rs / confirm.rs / selbar.rs / scroll.rs / tip.rs
  mem.rs / tray.rs
```

依赖方向：`platform/main → ui → render → theme/layout`；`ui` 只读 `State`（OnPaint 消费标志除外）；`audio/` 零 UI/Win32；**绘制不改状态**。

---

## 4. 线程模型与音频

| 线程 | 职责 |
|---|---|
| UI（主） | State、命中、绘制 |
| cpal 回调 | 从 SPSC 环取样本、乘增益、写设备；**不分配、不加锁、不 IO** |
| 解码线程 | symphonia 解码 → 归一化 → 下混 → 重采样 → 环；AboveNormal |
| 扫描线程 | 后台遍历/解析，原子进度/取消 |
| 封面线程 | WIC 中心正方形裁切 + 缩放 192px、按魔数识别内嵌格式、磁盘缩略图 |

- 切歌用 `gen`；seek 用 `flush_epoch`；环容量按时长定容（64KB–1MB），由回调消费。
- 设备丢失：`err_fn` 置 `stream_dead`，UI 帧内 `Output::rebuild_with(device, buffer)`；设置页切换输出设备/缓冲大小立即重建，缓冲 `BufferSize::Fixed(buffer)` 在非 0 时生效。
- 切歌淡入淡出斜坡时长由 `Shared.fade_ms`（`cfg.fade_ms`）动态决定，0 为关闭。
- 后台播放关闭 Win11 EcoQoS；解码线程提优先级。
- 支持格式：`flac/mp3/m4a/mp4/aac/wav/ogg/oga`；**Opus 不支持**（symphonia 0.5 没有解码器）。
- ReplayGain 只衰减不放大；`cfg.replay_gain` 可在设置页切换并立即作用于当前播放。
- 播放控制入口 `app::{play_at, toggle_play, step_track}`；自动续播按 `shared.finished()` + 已播时长判定且受 `cfg.auto_next` 控制。

---

## 5. 数据、滚动与缓存

- `Track { path, title, artist, album, duration, album_idx, cover_offset, cover_len, mtime, gain, py, size, ... }`；`py` 是扫描期生成的拼音搜索串，`size` 是文件大小（用于缩略图失效）；死槽位保留但清空重字段，下标永不回收。
- 视图行表：`order`（当前视图曲目下标）→ `rows` / `row_y` / `rows_h`。所有命中与滚动用同一份。
- **统一滚动上限**：`ui/content::scroll_max(s, l)` 供滚轮与命中使用；各绘制表用同一公式算本地上限（滚动条需要知道内容高度）。首页整页滚动（含 Hero），详情页/网格只滚内容区；行高统一走 `layout::{list_row_h, queue_row_h, card_row_h}`，绘制、命中、滚动上限与封面 want 集合同源。
- `State::list_view_h` / `list_top_offset`：每帧由 `main.rs` 按当前视图写入，供 `ensure_visible`；首页偏移 = `home_list_top - view_top`，详情页偏移 = `detail_list_top - view_top`。
- 设置页分页内容高度：`ui/settings.rs::max_scroll`；控件命中用 `y0 = settings_view().top - scroll_list`。
- 封面：`COVER_PX = 192`；缓存唯一入口 `State::sync_covers`。`want_set` 按当前可见视图统一收集（当前播放 / 详情主图 → 队列弹窗 → 当前可见列表与网格行），**上限 18**，遵循 `cfg.show_covers`。`state/cache.rs` 按专辑稳定 key 共享封面，无专辑标签的多首曲目按路径 `track_cover_key` 生成单曲独立 key，歌手头像取该歌手曲目中第一张可用封面；无封面时回退 `theme::cover_grad(i)` 渐变 + 首字母。
- 封面去锯齿：所有封面用 `gfx::draw_cover_on` / `mask_cover_ring`（2px、圆角连接）按所在表面色盖遮罩环；`blit_cover` 不再画额外的半透明暗环（曾导致浅色背景圆角出现灰/黑点），只用 `HighQualityBicubic + AntiAlias + Half + WrapModeClamp` 并恢复像素偏移模式。沉浸页封面遮罩改用 `argb(16,0,0,0)` 的极淡暗线。
- 隐藏到托盘 / 最小化：`compact_covers` 按当前曲目封面 key 保留；切换视图/重扫释放不再需要的封面。
- 封面解码线程用 `image_ext` 按魔数给临时文件正确扩展名（`.jpg/.png/.gif/.bmp/.tif/.webp`），`IWICBitmapClipper` 先取中心最大正方形再缩放，避免非方形封面拉伸；磁盘缩略图带 `(path, offset, len, fsize, px)` 键。
- 曲库缓存 `scan.bin` 魔数 `SCN6`；配置 `positions`（上限 200）、`recent`（上限 100）、`plays`（上限 50）。
- 内存与 CPU 目标保持 §1-6；新增缓存必须写清“上限 + 失效规则 + 实测”。

---

## 6. 输入与事件

- `event/click.rs`：左键抬起；调音量/进度/队列拖拽收尾（滑块走 `event/slider::on_release`）→ 调层（确认/右键/队列）→ 顶栏 → 设置 → 侧栏/底栏 → 内容控件 → 行 → 多选/双击。
- `event/press.rs`：按下先交给 `event/slider::on_press`（音量轨 / 底栏进度 / 沉浸页进度），未命中再建立队列行拖拽、记录 pressed_*、标题栏拖动。
- `event/motion.rs`：拖拽优先（滑块走 `event/slider::on_move`，队列行拖拽仍在本文件）；否则更新 hover（含卡片/网格、侧栏歌单项、设置控件、顶栏按钮），按 `main_panel / side_panel / bar_panel / title_panel` 精准失效；`HOVER_LEAVE` 清空悬停。
- `event/keys.rs`：空格播放/暂停；←→ 切歌；↑↓ 音量（弹 OSD）；Ctrl+A 全选；Ctrl+F 搜索；Esc 顺序：歌单删除确认 → 快捷键录制 → 关闭确认 → 设置子页 → 设置根（退出设置）→ 扫描取消 → 多选 → 右键菜单 → 队列弹窗 → 搜索 → 沉浸 → 专辑/歌手详情返回 → 歌单返回 → 首页。
- 全局快捷键：`hotkeys.rs` 用 Win32 `RegisterHotKey` 注册 7 动作（播放/暂停、上一首、下一首、快退 5 秒、快进 5 秒、音量加、音量减），`WM_HOTKEY` 写 pending 并经 `tray::wake()` 唤醒主循环执行；设置页支持录制、冲突检测与清空全部。
- 右键弹层：`ctx.rs`，两种用途共用一套位置/悬停/收起逻辑，由 `State::ctx_kind` 选择：
  `CtxKind::Track`（播放 / 下一首播放 / 复制标题）、`CtxKind::AddToPlaylist`（详情页「加入歌单」，条目是歌单名）。
  **禁止**再建第二套弹层——两套收起条件是历史上"菜单关不掉、整窗点不动"的根因。
- 关闭：`cfg.close_action` 0 询问 / 1 托盘（默认）/ 2 直接退出；托盘/媒体键在 `tray.rs`；系统主题变化由 `WM_SETTINGCHANGE` 置 `THEME_CHANGED` 在绘制帧处理。

---

## 7. 构建与验证

```text
cargo check                  # 必须 0 error 0 warning
cargo clippy -- -D warnings  # 必须 0 warning
cargo test                   # 当前 61 项全绿
cargo build --release        # 交付前必须过
```

- `cargo run --release` 的实机验收由维护者执行。
- 新增纯逻辑（解析、缓存淘汰、环形缓冲、节拍分类、几何、拼音搜索串）必须配单测。
- 文档改动后同步本节数字（测试数量）。

---

## 8. 判定口径与已知技术债

- “已完成” = 代码落地 + `cargo check` 0/0 + clippy 0 + 相关单测；**不等于实机通过**。
- 已知技术债：
  - 无 DPI 缩放（P2-2）。
  - Opus / APE / WMA 不支持（symphonia 限制）。
  - 音频页「采样率」分段为只读展示（按声卡自适应），不支持手动指定。
  - Ctrl+K 命令面板已明确砍掉；逐字歌词不做（逐行模型节省内存）。
  - 封面按当前可见视图懒加载（上限 18），滚动时释放不可见项。
  - ~~顶栏按钮 id / 部分旧 `ids` 常量与遗留事件分支仍在~~：2026-12 已清理（删掉永不可达的 `ALBUM_BACK` / `IMM_CORNER` 分支、只写不读的 `State::album_origin`、从未构造的 `Icon::Queue/Check/More`）。
  - ~~设计稿设置页的若干视觉开关尚未接入配置~~：2026-12 已全部接线（见 §2.6 / §13.13）。
- 新增交互前先查 `ui/ids.rs` 是否已有 id，避免撞号；新增绘制前先查 `ui/widgets.rs` / `ui/library.rs` 是否已有共用函数。

---

## 9. 文档维护责任

| 改了什么 | 必须同步 |
|---|---|
| 新增/删除功能、快捷键、配置项 | `README.md` + 本文 §0 / §2 |
| 布局尺寸、色板、字体、组件 | 本文 §2 + `README.md`（外观） |
| 视图、命中顺序、滚动策略 | 本文 §2.3–§2.5 / §5 / §6 |
| 音频、缓存、线程 | 本文 §4 / §5 |
| 技术债、路线、限制 | 本文 §8 / §13 |
| 单测数量、验证命令 | 本文 §0 / §7 |
| 验收口径 | 本文 §10 |
| 日志路径、缓存魔数、配置键 | `README.md`（配置）+ 本文 §5 |
| 设计稿结构/文案 | `rustplayer-UI/modern-mainstream.html` |

---

## 10. 验收清单（维护者实机）

**视觉**
1. 深/浅各看一次：侧栏、顶栏、首页 Hero、歌曲表、网格/列表、详情 Banner、队列整页/小窗、设置 5 页、沉浸页；跟随系统主题切换生效。
2. 切换强调色 5 组，主按钮/选中态/进度/图表颜色跟随；深浅主题对比度可读。
3. 列表滚到顶/底无越界；表头不被压；当前曲 3px 竖条 + 均衡器 + 强调色标题；真实封面覆盖歌曲行/网格/列表/底栏/沉浸/队列/歌手，**边缘无锯齿毛边**，非方形封面不拉伸。
4. A-Z 仅在支持列表出现且可开关；滚动条只在溢出时出现；网格/列表切换与筛选/排序按钮状态正确；界面密度 3 档行高同步。
5. 顶栏左返回/前进、右侧 5 键、搜索框胶囊（**空且未聚焦时应有灰色占位，输入后文字可读**）、Win11 圆角（可关）/ Win10 直角、DWM 系统默认阴影存在、无白边黑边；正文微软雅黑、系统图标无彩边。
5.1 渐变底（首页 Hero / 详情 Banner）上的文字必须是**白色**而不是黑色；Hero 封面有 4° 倾斜。

**交互**
6. 首页 Hero 播放/暂停、查看专辑、全部歌曲标题进入完整歌曲页；无当前曲时播放第一首；**快速滚动后上方可见行仍可点击并正确选中**。
7. 歌手/专辑卡片点击进详情（卡片下标与真实歌手/专辑一致，不错位）；筛选（全部/无损/有封面）生效；卡片 hover 高亮与播放角标正常，**点角标直接播放**；同一歌手的「英文别名 + 中文名」归为同一组；详情「播放全部」+「加入歌单」（无歌单时自动新建）；Esc/返回逐级退出。
8. 侧栏歌单折叠/文件夹折叠会推动下方分组；歌单点进详情、添加歌曲、重命名、删除（删除确认框）、随机播放、页内筛选。
9. 队列弹窗/整页：播放、移除、清空、保存为歌单、拖拽重排；队列行高/命中一致。
10. 设置：5 分页切换、滚动、所有开关与分段即时生效（自动扫描/递归/通知、显示封面/A-Z、密度、圆角、主题跟随系统、断点续播、自动下一首、记住模式/音量、淡入淡出、快捷键录制、输出设备与缓冲）。
11. 搜索：输入过滤（中文全拼/连写/首字母、多词 AND）、点结果/双击播放、Esc 清空；点搜索框外失焦。
12. 沉浸页：返回、上一首/播放/下一首、进度点击 seek、歌词点击跳句、右上循环「原文/双语/翻译」；覆盖全窗（无侧栏/顶栏/底栏）。
13. 多选条、右键菜单、关闭确认框、托盘与媒体键、全局快捷键（默认 `Ctrl+Alt+Space/Left/Right`）、Toast 与音量 OSD。

**数据与性能**
14. 关窗再开：窗口盒、主题、强调色、音量、播放模式、折叠状态、歌单、队列、断点续播位置、最近播放、统计恢复。
15. 重扫：新增/修改/删除同步；后台不冻结；删除文件夹后列表刷新；`scan.bin` 魔数不匹配时自动重扫。
16. 内存：1200×800 常态 ≤15MB、峰值 <20MB（`measure.ps1` + 任务管理器）；封面缓存不超过 18 张。
17. CPU：暂停空闲 ≈0；前台播放 <3%；隐藏播放 <1%。
18. 音频：隐藏播放 30 分钟无爆音；FLAC 192k 与 5.1 设备各一次；`[audio] underruns` 不增长；切换输出设备/缓冲与淡入淡出生效。
19. 125%/150% 缩放下图标与文字锐利（DPI 缩放未实现，仅检查不变形）；Win11 Fluent / Win10 MDL2 两套字体下无豆腐块、无空白按钮。

---

## 11. 与 Agent 协作的交付格式

1. **方案**：需求理解 / 影响面 / 修改计划 / 风险（用户已明确要求直接实施时可略）。
2. **代码**：按本文铁律与分层；只改相关文件。
3. **验证**：贴 `cargo check`、`cargo clippy -- -D warnings`、`cargo test`、`cargo build --release` 的真实输出尾部与退出码。
4. **diff 摘要**：文件 → 改了什么 → 为什么（表格）。
5. **未做 / 遗留**：列出没做的事与原因。
6. **实机清单**：按 §10 编号列出需要维护者验证的项。

---

## 12. 排查手册（索引）

| 症状 | 先查 |
|---|---|
| 点错东西 / 点不动 | `ui/ids.rs` id 冲突；`ui/mod.rs::hit_test` 顺序；`ui/settings.rs` 几何与绘制是否同源 |
| 悬停不亮 | `event/motion.rs` 是否把对应 hover 写入 State 并失效正确面板（顶栏/底栏/内容/侧栏） |
| 列表滚动位置与画面不符 | `content::scroll_max`、`list_top_offset`、`draw_song_rows` 的 scroll 是否同一份 |
| 弹层闪烁 / 消失 | 弹层是否按开关补画、是否进整帧重绘条件 |
| 设置页滚不动/滚过头 | `settings::max_scroll` 是否与绘制页底一致 |
| 首页 Hero 不刷新 | `State::playing` 是否由画帧同步；`HERO_PLAY` 分支 |
| 封面一直占位 / 同名曲目封面串台 | `app::want_set` 是否覆盖当前可见行；`state/cache.rs::track_cover_key` 是否为无专辑标签曲目生成独立 key；`render/cover.rs::image_ext` 是否按魔数给临时文件正确扩展名 |
| 封面边缘锯齿 / 彩边 | `gfx::mask_cover_ring` 是否按所在表面色盖环；`blit_cover` 是否用 `WrapModeClamp`；图标字体是否 `ANTIALIASED_QUALITY` |
| 窗口阴影消失 | `main.rs::make_frameless` 是否保留 `WS_CAPTION \| WS_THICKFRAME`；`window_proc.rs` 是否把 `WM_NCACTIVATE` / `WM_NCPAINT` 交回 `DefWindowProc` |
| 快速滚动后上方歌曲点不动 | `ui/content.rs::hit_rows` 首页整页滚动可见上限是否从 `l.main_y` 起算 |
| 隐藏后 CPU 高 | ticker 可见性 `IsIconic` + `tray::is_hidden` |
| 播放卡顿 / 爆音 | `[audio] underruns`；环容量；EcoQoS；解码线程优先级；回调是否分配/加锁；淡入淡出/缓冲设置 |
| 全局快捷键无效 | `hotkeys::register_all` 是否注册；`WM_HOTKEY` → `tray::wake()` → `OnNotice` → `hotkeys::take_pending()` 链路 |
| 图片脏边 | 阴影外扩是否包含在失效区；`paint_panels` 是否先铺底 |

---

## 13. 设计稿还原待办（进行中，2026-12）

> 基准：`rustplayer-UI/modern-mainstream.html`。只还原**视觉与结构**，矢量图标继续用系统图标字体（§2.5.1）。
> 每阶段独立可交付：改完即跑 `cargo check`，阶段末跑 §7 四条命令。做完一项把 `[ ]` 改 `[x]` 并在§2 同步尺寸/字号。

### 13.1 文字颜色出口事故（最高优先，P0）

- [x] **现象**：首页 Hero 的「继续收听」/ 标题 / 副标题、详情页 Banner 的 kind / 标题 / stat、歌手头像首字母、确认框主按钮文字全部渲染成**纯黑**。
- [x] **根因**：`text*` / `label*` / `text_center_y` 属 GDI 文字，`SetTextColor` 只取低 24 位。调用点传了 GDI+ ARGB（`ga(255, (255,255,255))`、`g_accent()`、`g_text2()`），高位 alpha=255，Windows 取 `0xFFFFFF` 当 BGR → 黑。反之字面白是 `0x00FFFFFF`。
- [x] **修法**：新增 GDI 文字专用出口，禁止在文字调用点出现 `ga(` / `g_*()`：
      - `theme::c_on_grad()` → 渐变底上的主文字（白，COLORREF）
      - `theme::c_on_grad_soft()` → 渐变底上的次级文字：把白按设计稿 `opacity .82/.85` 与渐变色 `blend(accent, accent2, .5)` 预混（GDI 无 alpha，只能混底色）
      - 已有 `c_accent()` / `c_on_accent()` / `c_text()` / `c_text2()` / `c_mute()` 继续用
- [x] **调用点清单**（已用脚本扫出，改前再扫一遍确认无遗漏）：
      `ui/library.rs` 146 / 149 / 154（Hero）、254（歌手网格首字母）、366（详情头像首字母）、374 / 375 / 377（详情 kind/标题/stat）、`ui/confirm.rs` 96（主按钮文字）。
- [x] **验收**：Hero 标题白、副标题略淡可读；详情 Banner 白字压暗层上可读；浅深两主题都对；`cargo clippy -D warnings` 通过（不得用 `#[allow]` 掩盖）。用括号配对脚本全量复扫，文字调用点已无 `ga(` / `g_*()`。

### 13.2 搜索框占位与输入文字不可见（P0）

- [x] **现象**：搜索框里只有放大镜，看不到「搜索歌曲、歌手、专辑或歌单」占位；输入后也不易看出文字位置。
- [x] **根因**：胶囊与占位由 canvas 自绘，但原生 `EDIT` 子窗口以纯色刷（`edit_brush()` = 面板实色）整块盖在上面；系统不会让子窗口透出兄弟窗口的绘制，所以 canvas 画的占位被完全遮住。
- [x] **修法**：占位改由 EDIT **自己**画：`edit_proc` 拦截 `WM_PAINT`（先 `CallWindowProcW` 让原生控件画完，再叠占位），空且未聚焦时用 `c_mute()` 叠一层灰字。顶栏不再画占位（避免双层字）。未用 `EM_SETCUEBANNER`：它由系统按控件前景色算灰阶，深浅主题无法控制。
- [x] 聚焦时 `search_box` 描边用 `accent`、失焦用 `line`；EDIT 文字区左缘改 38（设计稿 `padding 0 14` + 15 图标 + `gap 9`），不再压住放大镜。
- [x] **验收**：未聚焦且空 → 显示灰色占位；聚焦 → 占位消失、可输入；切换深浅主题后占位与文字都可读；IME 拼字正常。**需实机复核**。

### 13.3 歌曲表列几何与行底宽度（P1）

- [x] **设计稿** `.thead,.trow`：`grid-template-columns:36px minmax(0,2fr) minmax(0,1fr) minmax(0,1fr) 50px`、`gap:12px`、`padding:0 10px`；行底覆盖整行（含 padding），`radius 8`。
- [x] **现状问题**：`layout::cols()` 用 `0.26/0.20` 百分比 + clamp 推列，与设计稿的 fr 分配不一致；`list::track_row` 行底宽 `r.w - 20`，右端停在内缘 20px 处，**时长列被切在行底外**。
- [x] **修法**：`cols()` 改为纯 fr 推导（新增 `COL_PAD=10` / `COL_GAP=12`，`flex = content_w - 10*2 - COL_IDX - COL_DUR - 4*12`，`2fr = flex/2`、`1fr = flex/4`）；行底改**整行宽**；专辑列右缘 = 时长左缘 - gap；行尾有移除图标时时长左让 24。
- [x] 表头 `#` 与行序号共用同一列中心；`player_bar` 之外不再自算列。
- [x] 单测 `song_columns_keep_the_design_two_one_one_ratio`：820 / 1200 / 1600 三个宽度下校验 2:1:1 与时长右缘。
- [x] **验收**：表头与行左缘逐列对齐；当前曲行底右端不切断时长；A-Z / 滚动条不压字。**窄窗重叠需实机复核**。

### 13.4 字号与字腔复核（P1）

- [x] 设计稿：行名 12/600、行 cell 11/400、时长 11/400（等宽）、序号 11/400、表头 10/500；当前实现一致，**不要**擅自放大。
- [x] `.hello` / `.view-title` 23/700 + span 14/400 `margin-left:10px`：新增 `widgets::title_with_meta`，按「实测标题宽 + 10」定位，替换掉首页 / 全部歌曲 / 歌手 / 专辑 / 歌单 / 队列 六处硬编码偏移。
- [x] **验收**：问候副标题、各页标题计数与标题的间距都是 10px，与字数无关。

### 13.5 首页 Hero 还原（P2）

- [x] tag 胶囊按设计稿自适应：`padding 5px 10px`、图标 12、gap 6、字号 10/600、底 `rgba(255,255,255,.18)`、圆角 99（宽度按文字实测）。
- [x] 两个按钮宽度按内容：`padding 0 16`、图标 14、gap 7、12/700（`layout::hero_btn_w`）。
- [x] 按钮几何统一到 `layout::{hero_inner, hero_btn}`，`content.rs` 命中与 `library.rs` 绘制同源；宽度测量走 `gfx::measure_w`（命中路径没有 HDC）。
- [x] 封面 132×132 r10 + `rotate(4deg)`：新增 `gfx::draw_cover_rotated`，用 `GdipSaveGraphics`/`RestoreGraphics` 成对收口世界变换。
- [x] **不做**：`::after` 的径向白色光晕（GDI+ 无原生径向渐变，用实心叠层会出台阶，见 §2.1 的阴影教训）。

### 13.6 详情页（歌手 / 专辑）还原（P2）

- [x] Banner 200 高、r16、底部压暗改成**竖向渐变**：新增 `gfx::fill_round_grad_v`，整块铺 `rgba(0,0,0,.05)→.55`，不再留硬横线。
- [x] 封面 `clamp(110,18vw,176)` → 1200 宽下 **176**；信息列 x = 封面右 + 26。
- [x] 文字锚点统一到 `layout::detail_text_anchors`（kind / h1 / stat 贴 Banner 底部向上堆叠），不再写死 `hy + 46/62/122`。
- [x] 第二个按钮：「加入歌单」（ghost，38 高 / `padding 0 20`）。复用 `ui/ctx.rs` 弹层，新增 `State::ctx_kind = CtxKind::AddToPlaylist`，条目来自配置歌单；没有歌单时自动新建一个再整体加入。
- [x] **验收**：仅播放全部 + 加入歌单两个按钮，几何走 `layout::detail_btn(i)`，命中与绘制同源。**需实机复核**。

### 13.7 歌手 / 专辑卡片还原（P2）

- [x] 卡片内边距按设计稿：歌手卡 `padding 14 10`、头像圆形、名字 13/600、曲目数 11/400 `margin-top 4`；专辑卡 `padding 8`、封面 r10、名字 12/600 `margin-top 10`、歌手 11/400 `margin-top 3`。几何集中到 `layout::{grid_cell_w, grid_cell_h, grid_cell, grid_badge}`。
- [x] hover 播放角标：歌手 36 圆（头像右下 6）、专辑 38 圆（封面右下 10），accent 底 + 白色 play。
- [x] 列表态（`.list-item`）62 高、`padding 0 12`、gap 14、缩略图 44 r7（圆头像用 50%）。
- [x] 点击角标 = 直接播放该歌手 / 专辑全部曲目（`Hit::card_play`，命中顺序在卡片之前）。
- [x] 网格滚动高度统一到 `layout::grid_content_h`（绘制 / 命中 / 滚轮同源）。
- [ ] **未做**：悬停时缩略图上的 42% 黑底 + 白 play 遮罩（画在封面上会与角标重叠，见 §13.11）。
- [ ] **验收**：网格/列表切换后角标行为一致；角标命中区不吞掉卡片本身的点击。**需实机复核**。

### 13.8 队列页与队列小窗还原（P2）

- [x] 队列整页列 `26 / 30 / 38 / 2fr / 1fr / 50 / 26`、gap 12、`padding 0 12` → 集中到 `Layout::queue_cols()`（返回 `QueueCols`）；绘制与命中（移除键）同源，不再手算 `x + w*0.62`。
- [x] 当前曲行序号 / 标题用 accent，行底 `picked || cur`。
- [x] 小窗：标题 13/700、计数跟标题实测宽度 + 8（不再写死 `x+92`）；缩略图 36 r5、标题 12/600、歌手 10/400、时长 10/400、移除 15。
- [x] 小窗位置 `bottom = 底栏高 + 14`、`max-height 60%`（`queue_rect` 已按 `bar_y` 自适应）。
- [ ] **验收**：两处行高/字号/缩略图尺寸一致；拖拽重排命中与高亮不变。**需实机复核**。

### 13.9 播放栏还原（P2）

- [x] `.ctr .buttons gap 24` → 传输组中心距 63（`prev_c/next_c`），`mode_c` 126；`.play` 渐变改 `accent → #9B6BFF`（固定紫，不再跟 `accent2`）。
- [x] `.pg-line`：总宽 `clamp(680, 42%, 520)`… 实为 `min(bar_w*0.42, 520)`，轨道两侧各让 34（时间）+ 12（gap）；时间锚点走 `layout::progress_time_x()`。
- [x] `.bar-left`：曲名 13/600、歌手 11/400（原 14/12）。
- [x] 模式键与上一首/下一首静息色改 `t2`（`g_text2()`），`on` 用 accent。
- [ ] **验收**：底栏三段（左曲目 / 中传输 / 右音量）在 1200 与 900 宽下都不与相邻段重叠。**需实机复核**。

### 13.10 顶栏 / 侧栏 / 设置页像素级对齐（P3）

- [x] 顶栏：返回 28–58、前进 70–100（`gap:12`）、搜索左缘 `main_x + 118`；搜索框宽 `clamp(100, 300)`。
- [x] 右侧：设置与最小化之间 21（`gap 4 + winsep 1 + margin 12`），最右关闭右缘 = `main 右 - 28`。
- [x] 侧栏：品牌块左 24；`.nav` 图标中心 +20、文字 +40；「发现」左 26；折叠头箭头 +18、文字 +30。
- [x] 设置页：`.set-close` 右 22 / 上 22；内容区左右 padding `clamp(18,3.5vw,40)`；卡片宽 `min(可用, 760)`（`settings_card_w`）；卡片内边距常量 `CARD_PAD_X = 22`。
- [ ] **验收**：所有数字与设计稿 CSS 一一对应；窄窗下不重叠。**需实机复核**。

### 13.11 未纳入本轮的差异（明确不做，登记在案）

- Hero `::after` 径向光晕、卡片 `box-shadow` 的彩色投影（设计稿 `rgba(124,92,255,.45)`）：GDI+ 只有实心叠层，做了就是脏边。
- `letter-spacing`：GDI `TextOutW` 无字距控制；中文场景影响极小，不做。
- `backdrop-filter` / CSS 过渡曲线：桌面端以固定帧动画替代，不追求逐帧一致。
- 设计稿 700/900/520 三个响应式断点里的「隐藏侧栏 / 折叠专辑列 / 隐藏封面」：本播放器最小窗宽另有约束，只保证不重叠。
- 网格列表态的 hover 缩略图黑色遮罩：与 hover 播放角标位置重叠，保留角标这一套。

### 13.12 从 sonvel 移植的功能（2026-12）

- [x] **歌词增强（逐行）**：`lyrics.rs` 改为 `LyricLine { t, text, sub }`，支持 UTF-8 / GB18030（动态 Win32 `MultiByteToWideChar`）、大小写不敏感 `.lrc`、多时间戳、`[offset]`、增强型逐字标签只取文本（不存词级时间轴）、翻译行（同时间戳第二行 / `原文 / 翻译` / 英文紧接中文）。沉浸页右上歌词图标弹出列表选择「原文 / 双语 / 翻译」（`lyric_menu` 状态，Esc / 点外部收起），配置 `lyrics_display` 持久化。
- [x] **按曲目断点续播**：配置 `positions`（路径→毫秒，上限 200 条），切歌 / 暂停 / 退出写入，播放某曲自动续播；队列恢复仍用 `queue_ms`。`saved_position` 忽略片头 3 秒与片尾 2 秒。
- [x] **歌单增强**：名称规范化（trim / 折叠空白 / ≤32 字符 / 忽略大小写查重）；5 色主题色 `tone`（侧栏色点、总览封面块、详情标题色条）；详情页「随机播放」与页内筛选（第二个原生 EDIT）、曲目数与总时长；重复加入幂等并 Toast 提示。
- [x] **搜索增强**：`pinyin_search.rs`（新增 `pinyin` 依赖）扫描期生成标题/歌手/专辑全拼+连写+首字母搜索串，写入 `Track.py` 与 `scan.bin`（MAGIC `SCN6`）；搜索按空格分词 AND 匹配原文与拼音。
- [x] **Toast / OSD**：`State::toast_msg / notify / osd` + `TOAST_TIMER` 自动收起；`ui/tip.rs::draw_toast` 画在底栏上方；配置保存失败、扫描不完整/解析失败、音频错误、托盘不可用、歌单操作均有中文提示；↑↓ 与音量区滚轮调音量时弹「音量 N%」。
- [x] **音量区滚轮**：指针在音量轨 / 喇叭附近滚轮步进 ±5%，写回配置并即时生效。

### 13.13 全量功能完善（2026-12）

- [x] **封面**：WIC 中心正方形裁切（非方形不再拉伸），主角封面 192px；无标签 MP3 按单曲独立封面 key，不再整组共用；所有封面按所在表面色盖一圈遮罩环消除锯齿。
- [x] **设置页接线**：主题跟随系统（`WM_SETTINGCHANGE`）、启动自动扫描、递归扫描、扫描完成通知、显示封面、显示 A-Z、界面密度（紧凑/标准/宽松）、窗口圆角、断点续播、自动下一首、记住模式/音量、切歌淡入淡出时长、输出设备切换与缓冲大小。文件夹行显示曲目数与大小，媒体库统计扩展为总时长/播放次数/最常播放/最近播放。
- [x] **交互收尾**：歌单删除确认框；歌单重命名冲突保留输入框；首页整页滚动后上方可见行命中修复。
- [x] **全局快捷键**：Win32 `RegisterHotKey` 七动作、设置页录制与冲突检测、清空全部；`WM_HOTKEY` 经托盘 Notice 唤醒主循环执行。
- [x] **歌词内嵌**：FLAC `LYRICS` Vorbis Comment 与 MP3 ID3v2 `USLT` 帧，UTF-8/GB18030/UTF-16 解码。
- [x] **网格筛选**：歌手/专辑页「全部/无损/有封面」，绘制、命中、滚动上限、封面 want 集合同源；排序按钮（按名称/按曲目数）已全部移除，固定按名称/A-Z 顺序展示。
- [x] **歌手 / 专辑页交互修复**：`hover_card` / `card_idx` / `card_play` 统一使用真实下标，修复专辑页悬停无效果与点击错位；`norm_artist` 合并中英混排别名（如「G.E.M. 邓紫棋」与「G.E.M.邓紫棋」）。
- [x] **日志**：`log.rs` 按天轮转、保留 7 天，纯 std，记录启动/扫描/音频/配置关键事件。
- [x] **窗口阴影与字体**：保留 captioned thick frame 并把 `WM_NCACTIVATE` / `WM_NCPAINT` 交回 `DefWindowProc` 恢复 DWM 默认阴影；客户区自绘 1px `line-2` 外框跟随系统圆角；正文微软雅黑，系统图标字体灰度抗锯齿消除彩边。
- [x] **封面全链路**：按魔数识别内嵌图扩展名，WIC 中心正方形裁切，`want_set` 覆盖当前可见列表/网格/底栏/沉浸/队列/详情（上限 18）；所有封面用容器表面色盖遮罩环去锯齿。
- [x] **封面边缘清理与沉浸页描边**：去掉 `blit_cover` 里多余的半透明暗环（浅色背景圆角灰/黑点的根因），遮罩环用 2px 圆角连接描边覆盖锯齿；沉浸页封面描边改为 `argb(16,0,0,0)` 极淡暗线。
- [x] **滑块拖动统一封装**：新增 `slider.rs::SliderKind` 与 `event/slider.rs::{on_press, on_move, on_release}`，音量轨、底栏进度条、沉浸页进度条共用一套状态与收尾；沉浸页进度条支持拖动预览、同步歌词与松手 seek。
- [x] **沉浸页体验修复**：背景改为 1/4 分辨率 + 强箱式模糊 + HALFTONE 放大消除像素马赛克；未选中歌词对比度提高（邻近 0.90 / 其余 0.70，深色 `scrim` 128→160）；歌词区顶部 140（略高于封面）、底部 `h-80`（再上收 50）；双语固定上下两排（上原文下翻译），歌词解析支持 CJK↔拉丁双向自动拆分与无空格 `/`；右上歌词区改为系统 `Icon::Lyric` 圆形图标，点击弹出「原文 / 双语 / 翻译」下拉列表；切到无译文歌曲的双语/翻译模式时 OSD 明确提示。
- [x] **设计稿与文档同步**：`rustplayer-UI/modern-mainstream.html` 对齐实际软件全部页面与设置项；`README.md`、本文 §0–§13 同步最新代码规模、配置键、缓存 `SCN6`、接线现状与测试数量。
- [ ] **未做**：Ctrl+K 命令面板（明确砍掉）；DPI 缩放（技术债 P2-2，保持物理像素布局）；逐字歌词（逐行模型节省内存）；音频采样率手动指定（按声卡自适应）。
