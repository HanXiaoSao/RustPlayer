# RustPlayer 开发规范

> 本仓库唯一的开发规范。`README.md` 面向使用者，`TODO.md` 只做任务跟踪；三者冲突以本文为准。
> 版本 `0.1.0`（未发布）。Windows 本地音乐播放器，Rust + Win32 + GDI/GDI+ 全自绘，无第三方 UI 框架。

**技术立场**：保持 Windows 原生自绘；按责任边界分层，不按目录数量分层；内存有硬指标（1200×800 下峰值 < 20MB、常态 ≤ 15MB），每一 MB 必须有归属、上限与失效规则；界面扁平化（无面板底色、无渐变、无悬浮胶囊），图标只走系统图标字体。

---

## 目录

| 节 | 内容 | 什么时候读 |
|---|---|---|
| §0 | 项目现状与入手顺序 | 新会话第一件事 |
| §1 | 铁律 + 任务卡硬需求 | 每次动手前 |
| §2 | 开发规范（分层 / 命名 / 样式 / 图标 / 内存 / checklist） | 写任何代码前 |
| §3 | 目录与文件组织 | 新建文件 / 拆模块前 |
| §4 | 构建与验证 | 每次交付前 |
| §5 | 提交流程与审查 | 提交 / 合并前 |
| §6 | 文档维护责任 | 改完功能后 |
| §7 | 架构要点（线程 / 绘制 / 数据 / 音频 / 扫描 / 持久化） | 不熟悉某块时 |
| §8 | 关键机制与已知陷阱 | 遇到"代码没错但没效果"时 |
| §9 | 代码地图（想改 X 去哪） | 定位文件时 |
| §10 | 现状 / 路线 / 技术债 / 明确不采纳 | 不知道做什么时 |
| §11 | 验收清单 | 交付前 |
| §12 | 历史决策 | 想改设计时 |
| §13 | 与 Agent 协作的交付格式 | 交付时 |
| §14 | 排查手册 | 出 bug 时 |

---

## 0. 项目现状

**是什么**：单人维护的 Windows 本地音乐播放器，40 个源文件 / 约 1.31 万行。界面全部 GDI/GDI+ 自绘；搜索框是原生 `EDIT` 子窗口；配置是手写 JSON；曲库采用"启动读缓存 + 后台校准"。

**能力边界**

- 播放：FLAC / MP3 / M4A（AAC + ALAC）/ AAC / WAV / OGG Vorbis；按声卡自适应采样率与声道；播完自动续播；拖拽 seek；歌词与进度同源。
- 曲库：多文件夹递归扫描、专辑聚合、歌手列表（按歌手排序）、A-Z（中文按拼音）、搜索、播放队列（快照语义 + 重启恢复 + 拖拽重排）、自建歌单三页。
- 扫描：后台线程执行，有原子进度与取消；重扫同步新增 / 修改 / 删除。
- 界面：扁平化深浅两套主题、列表（行高 56，行首序号 + 40px 封面）、沉浸页、右键菜单、贴底播放栏、多选批量条、关闭确认、系统托盘 + 媒体键；Win11 系统圆角、Win10 系统直角。
- 图标：全部走系统图标字体（Segoe Fluent Icons → Segoe MDL2 Assets 自动降级），入口 `render::gfx::draw_icon`。

**质量现状**：`cargo check` 0 error 0 warning、`cargo clippy` 0 warning、`cargo test` 35 项全绿。多数功能只过了编译与单测，**未做完整实机验收**（判定口径见 §10.1）。

**入手顺序**：§1 铁律 → §2（重点 2.1 / 2.6）→ §9 地图 → §10 路线。
**当前禁区**：不动 `.workbuddy/`、`target/`、`test_flac100/`（2.6G 测试音频）；不改版本号；不新增依赖（除非维护者点头）。

---

## 1. 铁律（违反一次即驳回）

| # | 规则 | 说明 |
|---|---|---|
| 1 | **构建与运行分工** | Agent 可自跑 `cargo check` / `cargo build` / `cargo clippy` / `cargo test`；**`cargo run --release` 的实机验收由维护者做**。每次回传真实输出尾部与退出码 |
| 2 | **不改版本号** | `Cargo.toml` / `Cargo.lock` 的 `version`、任何 tag，只有明确要求才能动 |
| 3 | **纯模块零 UI、零 GDI** | `audio/` 只允许 std / cpal / symphonia；`audio_ring.rs` / `ticker.rs` / `lyrics.rs` 只允许 std；`scan.rs` / `scan_cache.rs` / `flac.rs` 只允许 std + 元数据，**不得 use crate::ui / render / winapi** |
| 4 | **不顺手重构** | 只改与任务直接相关的行；不重排函数、不批量改名、不调格式。大规模重构需明确授权 |
| 5 | **不动禁区** | `.workbuddy/`、`target/`、`test_flac100/` |
| 6 | **一次提交只做一件事** | 功能、重构、格式化必须分开 |
| 7 | **先方案、后代码（默认）** | 除维护者明确说"直接改 / 立即修改 / 开始写代码 / 都可以"外，任何改动先出文字方案 |
| 8 | **内存有硬指标，禁止无界缓存** | 对外目标：1200×800 下峰值 < 20MB、常态 ≤ 15MB（Private Bytes）。每个缓存仍须写清"上限 + 失效规则"（§2.6） |

### 1.1 任务卡硬需求

| # | 要求 | 违反表现 |
|---|---|---|
| H1 | 先输出「需求理解 / 影响面 / 修改计划」，等确认后再改代码 | 不说明就甩 patch |
| H2 | 只改任务卡列出的文件 / 模块；禁止无关重构、格式化、重命名、新增依赖 | diff 里出现"顺手"改的行 |
| H3 | 每次修改给出 **diff 摘要**（文件 → 改了什么 → 为什么） | 只说"改好了" |
| H4 | 执行验证命令，回传真实输出与退出码 | 编造"测试通过"、只贴结论 |
| H5 | 验证未通过不得声称完成；连续两轮失败必须暂停并输出分析 | 反复试错、不报告失败 |
| H6 | 不碰 CI/CD、不操作生产环境、不读取密钥 | 任何一条即事故 |
| H7 | 影响面扩大或需求不明确，立即提问，不得自行扩权 | 默默加需求 / 改别的模块 |

**冲突解释**：H1 = §1-7 的强化版；H2 = §1-4 的强化版；H7 兜底。任务卡给了测试命令就跑那条，没给就跑 `cargo check` + `cargo test` + `cargo clippy` 并回传退出码。

---

## 2. 开发规范

### 2.1 分层与依赖方向（按责任分层）

| 责任层 | 落点 | 允许依赖 | 不允许 |
|---|---|---|---|
| **domain** | `state.rs` 的 `Track`/`Album`/`View`/排序/队列规则，`flac.rs` | std | UI、render、Win32、音频设备 |
| **application** | `app.rs`（扫描编排、播放控制） | domain、audio、library、persistence | `ui`、`render`、绘制 |
| **audio** | `audio/`（mod/conv/decoder/output）、`audio_ring.rs` | std、cpal、symphonia | UI、GDI、`State`、Win32 |
| **library** | `scan.rs`、`scan_cache.rs`、`flac.rs` | std、flac | `State`、HWND、绘制 |
| **persistence** | `config.rs`、`scan_cache.rs` | std、flac | UI、Win32 |
| **ui**（命中 + 绘制） | `ui/*` | `state`（只读）、`layout`、`render`、`theme` | 写 `State`（OnPaint 消费标志除外）、文件 IO |
| **render**（像素唯一出口） | `render/*`、`theme.rs`、`layout.rs` | GDI/GDI+、`state`（只读） | 业务规则、文件扫描 |
| **platform/windows** | `main.rs`、`tray.rs` | winapi、nwg、`ticker` | 业务计算（只做消息与系统集成） |

**依赖单向向下**：`platform → ui → render → theme/layout`；`application → domain`；`state ↔ app` 不互相引用（公共逻辑放 `state.rs`，`app.rs` 只编排）。

**现存越界（技术债，§10.3 P1-4）**：`state.rs` 仍 `use crate::render::cover::{Cover, CoverDone, CoverJob}` 与 `use crate::edit_set_text`。这是事实描述，不是新代码的许可。

### 2.2 命名约定

| 类别 | 规则 | 示例 |
|---|---|---|
| 模块 / 文件 | 小写下划线，按职责单数命名 | `player_bar.rs`、`ticker.rs` |
| 绘制函数 | `draw_<区域或对象>` | `draw_sidebar`、`draw_az_rail` |
| 命中函数 | `hit_<同一区域>`，与 `draw_*` 同前缀 | `content::hit_rows` |
| 布局锚点 | 中心点 `*_c()`，矩形 `*_rect()` / `*_btn()` | `play_c()`、`sort_btn()` |
| 字形 / 图标 | 语义常量，不带形状 | `icons::PLAY` 而非 `triangle` |
| 颜色 | GDI 用 `c_*`，GDI+ 用 `g_*` / `ga()` | `c_text()`、`g_accent()` |
| 布尔 | 肯定式，禁止 `not_*` / `no_*` | `hover` |
| 状态字段 | 名词，不带类型后缀 | `queue_open`、`hover_btn` |
| 视图 | `View::<单数>` 是详情页，`View::<复数>` 是总览 | `View::Artist(i)` / `View::Artists` |

### 2.3 样式规范（单一出口）

#### 2.3.1 色板（冷中性，扁平化）

| 角色 | 深色 | 浅色 | 用途 |
|---|---|---|---|
| `page` | `#101012` | `#F5F6F8` | 整窗底（侧栏 / 列表 / 底栏同色） |
| `bar` / `menu` | `#1C1C21` / `#25252C` | `#FFFFFF` | 弹层表面、搜索框底 |
| `hover_bg` | `#1A1A1E` | `#F3F4F6` | 列表行悬停、图标底盘 |
| `sel_bg` | `#242429` | `#EBECEF` | 侧栏选中块、多选 |
| `line` | `#28282E` | `#E5E7EB` | 1px 分割线 |
| `text` | `#F2F2F5` | `#111827` | 主文字、歌名、进度已播 |
| `text2` | `#D6D6DC` | `#1F2937` | 次级正文 |
| `dim` | `#B8B8C2` | `#374151` | 侧栏未选中、控制键 |
| `mute` | `#92929E` | `#5B6472` | 歌手 / 专辑 / 表头 |
| `faint` | `#787884` | `#747C8A` | 序号、时长、A-Z、占位提示 |
| `accent` | `#F2F2F5` | `#111827` | 主操作 / 播放态（= 各自 `text`） |
| `scroll` / `scroll_hot` | `#3A3A42` / `#5A5A64` | `#D1D5DB` / `#9CA3AF` | 6px 滑块 |

**只有深/浅两色**：`accent` 就是各自模式的前景色（深色白、浅色黑），`on_accent` 取反。深色模式的 `mute/faint` 必须亮到能在 `page` 上辨认。

#### 2.3.2 只有黑白两色

- 没有配色方案：`theme::th()` 按 `DARK_MODE` 直接返回 `DARK_T` 或 `LIGHT_T`。
- 主色就是各自的前景色：深色白、浅色黑；`accent` 与 `text` 同值，`on_accent` 取反。
- 顶栏月亮/太阳只切深/浅；**不再有配色方案入口**，设置页也不再有「主题」「播放」两项。
- 深色模式的 `mute/faint` 必须亮到能在 `page` 上辨认；图标颜色走 `draw_icon` 的 ARGB→COLORREF 转换。

#### 2.3.3 组件基准

| 组件 | 规格 |
|---|---|
| 顶栏 | 高 64；左 Logo（accent 圆点 + 14/600）；搜索框 400×32、r8、`bar` 底 + 1px `line` 描边，放大镜中心 x=+17、INPUT 左缘 +32、高 18、上 +7（单行 EDIT 文字靠顶，必须自己居中）；右侧 5 键 32×32 热区、图标 16；点搜索框外任何地方立刻释放焦点 |
| 侧栏 | 宽 220、无底色，仅右缘 1px `line`；顶部留白 32；行高 40、r8；**纯文字**（不放图标），文字 13、左缘 20；选中 `sel_bg`、未选中 `dim` |
| 内容标题 / 表头 | 20/700；表头高 34，11/500 `mute` |
| 列表行 | 高 56；内容区左右各 16 留白；行首「序号 40（12/faint 居中）+ 封面 40（r4）」；歌名 14/500-600 `text`、歌手与专辑 12 `mute`、时长 12 `faint`；悬停底**满行高**（不再上下内缩）且右侧让出 44；当前曲左侧 3px 竖条 |
| 底栏 | 贴底通栏 80；进度轨贴最上沿、从客户区最左贯到最右（常驻 3px，悬浮/拖拽加粗到 5px 并露出进度点）；封面 48 r6；曲名 14/600、歌手 12 `mute`；播放钮 44 实心圆、填充用 `accent`；右侧「喇叭静音键 + 76px 横向常驻音量轨」+ 队列键；进度时间/音量百分比走 `ui/tip.rs` 的悬浮卡片（§2.3.6） |
| A-Z | 28px 宽悬浮带（右缘 10、距时长列 56），字母居中，11/400 `mute`，无底色；hover / 当前字母 `text` |
| 滚动条 | 6px、r3；默认 150 alpha，滚动 / 悬停加深；只在溢出时出现 |
| 菜单 / 开关 / 设置行 | 34 / 46×26 / 同列表高 56；设置根页一行一项 |
| 主操作 | 「播放全部」112×30 胶囊、`accent` 实心 + `on_accent` 文字；底栏播放钮同一套颜色，不再用墨色 |

#### 2.3.4 交互

| 交互 | 规范 |
|---|---|
| 悬停 | `control_fill`：静息无底 / 悬停 20 / 按下 30；列表行走 `hover_bg` |
| 滚动 | 滚轮**立即到位**；缓动只留给滚动条拖拽与 A-Z 跳转 |
| 选中行 | `sel_bg` + 歌名加重；当前播放行不加底色，只靠左侧竖条与字重 |
| 弹层 | 打开时吞掉整窗点击；点层外只负责关闭，不穿透 |
| 已舍弃 | 真毛玻璃、内嵌字体、宫格视图、迷你窗、面板底色/描边、封面取色渐变、悬浮胶囊底栏、底栏「更多」菜单 |

#### 2.3.5 动效

| 项 | 规定 |
|---|---|
| 唯一时钟 | `src/anim.rs`：`now_ms` + `ease_out` + `progress(start, now, dur)` |
| 时长分级 | `D_TAP=140` / `D_POP=200` / `D_PAGE=240` / `D_SLIDE=220`；**不要自己另定时长** |
| 帧间隔 | `D_FRAME=16`（60Hz），由 ticker 驱动 |
| 时间驱动 | 按「已过毫秒 / 总时长」插值，**不按帧数** |
| 进度来源 | 一律 `State::step_anim` 推进（绘制函数不许改状态）；有动画在跑时它返回 true，ticker 保持 16ms |
| 落点 | 页面切换 / 浮层：画完后盖底色蒙版淡入；按钮按下：缩到 0.97 再弹回；滚动：`chase` 时间驱动 |
| 新增动画 | 先在这里登记时长与落点，再写代码 |

#### 2.3.6 悬浮提示（tooltip）

- 唯一出口 `ui/tip.rs`：文案按按钮 id 集中登记，绘制只读 `State`；几何在 `layout.rs::tip_card` / `tip_progress_card`，文字与圆角走 `gfx.rs`，阴影走 `elevate.rs`（`Level::Card`）。
- 图标键悬浮显示功能说明；**播放模式键显示当前模式**（随机播放 / 列表循环 / 单曲循环），**喇叭键显示音量百分比**且拖动横向音量轨时实时刷新。进度轨按下/拖动时显示 `当前:总时长`。进度轨**仅悬浮**不弹提示、也不常显时间。
- 卡片 11/400、高 30、圆角走 `scale::R_MD`、左右内边距 10，`menu` 底；顶栏空间不足时翻到锚点下方。
- 重绘：鼠标事件只写 `State::tip_x/y` 锚点，`main.rs::refresh_tip` 用 `tip::dirty_rect` 失效新旧两处矩形（**含 elevate 阴影外扩 22px**，否则移走后留残影）；不用淡入动效，不整窗重绘。
- 音量拖拽的卡片贴在滑轨**下方、留在底栏内**（`layout::tip_vol_card`），避免每帧脏到主面板导致拖动掉帧。

### 2.4 四条军规

1. **单一出口**：颜色/字号/圆角只在 `theme.rs`；几何只在 `layout.rs`；文本与圆角矩形只在 `render/gfx.rs`；阴影只在 `render/elevate.rs`；按钮 id 只在 `ui/ids.rs`；图标码位只在 `ui/icons.rs`。
2. **纯模块不碰 UI**：见 §1-3。音频回调里不做 IO / 分配 / 等锁。
3. **禁止无界缓存**：任何 `HashMap` / `Vec` 缓存必须有上限与清理时机（§2.6）。
4. **先测量后优化**：以可复现数字为准（`mem.rs`、`measure.ps1`、`underruns`、CPU 采样），不靠"感觉快了"。

### 2.5 资源与图标

- 图标 100% 走系统图标字体：`draw_icon(hdc, char, cx, cy, size, color)`。
- 字体探测必须"`CreateFontW` → `SelectObject` → `GetTextFaceW` 读回真实族名"：找不到字体时 CreateFontW 不报错，会静默替换，读回名才能确认。
- Win11 = `Segoe Fluent Icons`，Win10 = `Segoe MDL2 Assets`；本项目用到的码位两者共通，找不到时自动降级，不出现豆腐块。
- 图标尺寸：顶栏 16（窗口键 12）、底栏 15–18、列表不用图标；侧栏不用图标。
- 不再用 `DrawLine` 拼图标；装饰性细线（文件夹折叠箭头）允许，语义箭头优先 `icons::CHEVRON_*`。
- 窗口圆角：只有 `DWMWA_WINDOW_CORNER_PREFERENCE = ROUND` 一条 DWM 属性，Win11 生效、Win10 忽略（自然直角）；不自绘圆角。

### 2.6 内存与性能纪律

**硬指标**：峰值 < 20MB、常态 ≤ 15MB（`PrivateMemorySize64` / 任务管理器「内存（专用工作集）」）。
**基准窗口 1200×800**；全屏 / 4K 不在本轮范围（单张后备缓冲就是 W×H×4，4K 全屏天然超限）。

| 项 | 规定 |
|---|---|
| 观测 | `mem.rs` 退出打印工作集峰值 + 私有字节；`measure.ps1` 采样启动/常态/最大化/隐藏/沉浸 |
| 1200×800 预算 | 后备缓冲 3.84MB · 曲库 1 万首 ≈4MB · 沉浸底图 0.23MB · 160px 主角封面 ≤3 张 0.3MB · 40px 行封面 ≤240 张 1.5MB · 音频环 0.25–1MB · 运行时 ≈1.5MB → 常态 10–13MB，峰值 14–17MB |
| 允许的缓存 | 后备缓冲、160px 主角封面（≤3）、40px 行封面（≤240，可见行 ±2 行）、磁盘缩略图（字节上限）、沉浸背景（1 张）、字体/画刷/量测/省略缓存 |
| 禁止 | 整张原图解码后再缩小（必须 WIC 缩放解码）；重复缓存同一份数据；无上限 `HashMap`；整文件读入内存再解析；绘制或音频回调里做重活 |
| 必须丢弃 | 隐藏到托盘 / 最小化（只留当前专辑 160px 封面）、切曲库、换主题、离开视口 |
| 新增缓存自检 | 交付时写清"上限 + 失效 + 实测增量"；没测就写"未测" |

**性能**：以可复现测量为准（滚动帧耗时、切页耗时、扫描耗时、**空闲 CPU**、**托盘后台 30 分钟的 underruns**）。空闲 CPU 目标 ≈0，前台播放 < 3%，隐藏播放 < 1%。

---

## 3. 目录与文件组织

```
src/
  main.rs         入口：GDI+ 启动、窗口创建、事件循环分派（约 830 行）
  platform.rs     Windows 绑定：DWM 圆角/边框、EcoQoS、DPI、窗口图标、崩溃落盘
  window_proc.rs  主窗口 / 画布两个 WNDPROC（只翻译消息，不碰业务状态）
  search_edit.rs  原生 EDIT 搜索框 + 它的全部静态状态（创建/定位/文本/悬停/改名借用）
  event/          输入事件：每个文件对应一类「用户做了什么」
    mod.rs          子模块声明
    click.rs        左键抬起：拖拽收尾 → 控件 → 行 → 多选/双击
    press.rs        左键按下：音量/进度/队列行拖拽、标题栏拖动
    motion.rs       鼠标移动：拖拽优先，其次悬浮命中与按面板脏标记
    keys.rs         键盘：空格/方向键/Ctrl+A/Ctrl+F/Esc 逐层退出
  state/          数据模型 + 曲库规则 + 视图状态 + 缓存（唯一权威）
    mod.rs          类型、State 结构、选择集、动效与滚动
    library.rs      专辑聚合、行表、排序、搜索、文件夹、A-Z
    queue.rs        播放队列、洗牌、播放模式
    cache.rs        封面缓存（唯一创建/释放入口）
    scan.rs         扫描任务生命周期
    playlists.rs    自建歌单增删改查
  app.rs          扫描编排、播放控制、封面预取 want 集合
  audio/          音频引擎                                  ← 红线：仅 cpal/symphonia
    mod.rs          Shared（环/时钟/错误码）+ Audio + Output（含设备重建）+ start_audio
    conv.rs         采样格式归一、5.1 下混、三次插值重采样（纯函数，带单测）
    decoder.rs      解码线程：symphonia 逐包 → 归一化 → 下混 → 无锁环
    output.rs       cpal 流构建 + 实时回调（淡入淡出、欠载处理，不分配不加锁）
  audio_ring.rs   SPSC 无锁环 + 按时长定容（纯 std、可单测）
  ticker.rs       重绘节拍器（事件驱动 + 可见性判定）
  anim.rs         动效时钟与时长表
  layout.rs       全部几何（只放矩形，不放状态）
  theme.rs        色板（深/浅两色）/ 字号 / 圆角 / 画刷助手
  config.rs       手写 JSON + 原子写 + 迁移
  flac.rs         元数据解析（ID3 / Vorbis Comment / MP4）  ← 零 UI/GDI
  lyrics.rs       LRC 解析                                ← 仅 std
  pinyin.rs       GB2312 首字母
  scan.rs         后台扫描 + 删除计划（纯函数）
  scan_cache.rs   scan.bin（SCN3）
  mem.rs          内存观测
  tray.rs         通知区域图标 + 菜单 + 媒体键
  render/
    mod.rs        整帧 / 面板脏矩形 / 绘制顺序
    gfx.rs        文本、圆角矩形、圆角路径、图标（draw_icon）、字体缓存
    cover.rs      封面解码线程 + WIC 缩放 + 磁盘缩略图
    elevate.rs    阴影唯一出口
  ui/
    mod.rs        Hit 结构 + hit_test 协调器（顺序即行为契约）
    ids.rs        按钮 id 唯一表（新增可点击元素先登记）
    icons.rs      图标码位表（唯一出现魔法字符的地方）
    top_bar.rs    顶栏 / 搜索框 / 窗口键
    sidebar.rs    纯文字导航 + 文件夹
    player_bar.rs 底栏绘制 + 命中
    content.rs    页面分派 + 库头 + 空态 + A-Z + 定位 + 命中
    library.rs    歌曲表 / 专辑列表 / 队列页
    list.rs       歌曲行唯一出口
    playlists.rs  歌单总览 + 复用件
    immersive.rs  沉浸页（模糊背景 + 歌词）
    settings.rs   设置页
    queue.rs      队列弹窗
    ctx.rs        行右键菜单
    confirm.rs    关闭确认
    selbar.rs     多选浮动条
    scroll.rs     滚动条
```

**按责任分层、不按目录数量分层**：本项目约 1.3 万行、单人维护，拆成八个顶层目录收益低于成本；边界靠 §2.1 与 review 守。

**文件规模参考**（`wc -l`，允许 ±5 漂移）：`main.rs` 834 / `state/mod.rs` 759 / `event/click.rs` 734 / `layout.rs` 591 / `render/gfx.rs` 582 / `state/library.rs` 564 / `ui/content.rs` 532 / `config.rs` 532 / `app.rs` 464 / `flac.rs` 443 / `scan.rs` 437 / `tray.rs` 400 / `ui/library.rs` 394 / `ui/immersive.rs` 377 / `search_edit.rs` 293 / `audio/conv.rs` 268 / `ui/settings.rs` 259 / `audio/mod.rs` 259 / `render/cover.rs` 237 / `state/queue.rs` 233 / `theme.rs` 232 / `render/mod.rs` 228 / `audio_ring.rs` 209 / `ui/player_bar.rs` 190 / `window_proc.rs` 185 / `ui/queue.rs` 183 / `scan_cache.rs` 166 / `ui/playlists.rs` 159 / `platform.rs` 158 / `ui/sidebar.rs` 157 / `render/elevate.rs` 156 / `ui/list.rs` 146 / `audio/decoder.rs` 142 / `audio/output.rs` 138 / `state/cache.rs` 135 / `ui/top_bar.rs` 134 / `event/motion.rs` 134 / `ui/confirm.rs` 133 / `event/keys.rs` 133 / `ui/tip.rs` 129 / `ticker.rs` 123 / `event/press.rs` 119 / `ui/search.rs` 108 / `lyrics.rs` 104 / `ui/ids.rs` 96 / `ui/mod.rs` 93 / `pinyin.rs` 93 / `ui/ctx.rs` 86 / `state/playlists.rs` 78 / `anim.rs` 59 / `ui/selbar.rs` 58 / `state/scan.rs` 55 / `mem.rs` 40 / `ui/scroll.rs` 38 / `ui/icons.rs` 32。

---

## 4. 构建与验证

```bash
cargo check                  # 必须 0 error 0 warning
cargo clippy -- -D warnings  # 必须 0 warning
cargo test                   # 35 项必须全绿
cargo build --release        # 交付前必须过
```

- `cargo run --release` 的实机验收由维护者执行（§1-1）。
- 新增纯逻辑（解析、缓存淘汰、环形缓冲、节拍分类）必须配单测。
- 性能/内存类改动必须给出前后测量数字，不接受"应该更快"。

---

## 5. 提交流程与审查

1. 一次提交只做一件事：功能 / 重构 / 格式化分开。
2. 提交信息：`<区域>: <做了什么>`，正文写"为什么"，不写"改了哪些行"。
3. 审查先看四件事：有没有越层依赖、有没有无界缓存、有没有裸 `btn` 数字、有没有在绘制里改状态。
4. 不提交：`.workbuddy/`、`target/`、测试音频、本机配置、崩溃日志。

---

## 6. 文档维护责任

| 改了什么 | 必须同步 |
|---|---|
| 新增/删除功能、快捷键、配置项 | `README.md`（用户可见） + 本文 §0 / §2.3.3 / §9 |
| 布局尺寸、色板、字号 | 本文 §2.3 |
| 线程模型、音频、扫描、缓存策略 | 本文 §7 / §8 |
| 技术债、路线、决策 | `TODO.md` + 本文 §10 / §12 |
| 验收口径 | 本文 §11 |

文档里出现"计划中"的条目，要么给 P 编号进 §10.4，要么删掉；不留悬空描述。

---

## 7. 架构要点

### 7.1 线程模型

| 线程 | 持有 | 职责 |
|---|---|---|
| UI（主） | `State`（`Rc<RefCell<>>`）、GDI+ 对象 | 消息处理、命中、绘制 |
| 音频回调（cpal） | `Arc<Shared>` | 从 SPSC 环取样本、乘增益、写设备；不等待、不分配 |
| 解码线程 | `Arc<Shared>` + mpsc | symphonia 解码 → 重采样 → 环；`ABOVE_NORMAL` 优先级 |
| 扫描线程 | 独立 | 遍历目录、解析元数据、原子进度 |
| 封面解码线程 | job/done 双通道 | WIC 缩放到 160 / 40，写磁盘缩略图 |
| ticker | `Arc<Ticker>` | 按状态决定下一次重绘间隔并 `InvalidateRect` |

### 7.2 绘制管线

```
WM_PAINT
  → render::paint_all（整帧）或 paint_panels（脏矩形）
      1. bg_fill（整窗单色 page）
      2. 顶栏
      3. 侧栏（右缘 1px 线）
      4. 内容区（settings | playlists | track_list | album_list | search | immersive）
      5. 底栏（进度线 + 左区 + 传输 + 右区）
      6. 弹层：排序下拉 → 队列弹窗 → 右键菜单 → 关闭确认（最顶层）
```

- 绘制函数只读 `&State`；`State` 的写入只发生在事件处理里（`OnPaint` 内只允许消费标志位）。
- 局部重绘必须按面板裁剪（`main_panel` / `side_panel` / `bar_panel` / `title_panel`），且每个弹层按**自己的开关**补画。
- 文本走 GDI `TextOutW` + `CreateFontW(CLEARTYPE_QUALITY)`；DIB 必须不透明，ClearType 才生效。

### 7.3 数据模型

- `Track`：路径、标题、歌手、专辑、时长、`album_idx`、封面偏移与长度、mtime。
- `Album`：key（专辑名 hash）、名称、艺术家、曲目下标。
- `State`：曲库、`View`、排序、选中、队列、歌单、缓存、悬停与动画状态。
- `rows` / `row_y`：当前视图的行表；绘制、命中、滚动共用同一份（不再各自算）。
- 视图：`Library` / `AllSongs` / `Artists` / `Artist(i)` / `Albums` / `Album(i)` / `Recent` / `Playlists` / `Playlist(i)` / `Queue` / `Settings` / `Search`。

### 7.4 音频实时安全

- 环：`audio_ring.rs` SPSC，写指针归解码线程、读指针归回调，`Acquire/Release` 交接；容量按设备时长（目标 0.5s，64KB–1MB）。
- 切歌用 `gen`、seek 用 `flush_epoch`：UI 只自增序号，真正的清环在回调里做，避免第二个写者。
- 回调：取样本 → 乘音量/ReplayGain → 4ms 欠载淡出、恢复淡入 → 写设备。**不 `lock`、不 `alloc`、不 IO、不 `notify`**。
- 后台播放防爆音：启动时关闭 Win11 EcoQoS（`SetProcessInformation(ProcessPowerThrottling)`），解码线程 `THREAD_PRIORITY_ABOVE_NORMAL`。平台调用留在 `main.rs`，`audio/` 保持零 Win32。
- 时钟：`elapsed_ms` 用「已输出交错样本数 ÷ (out_rate × out_ch)」换算，不写死 44.1k。
- **切歌任务必须带 `gen`**：`DecodeTask = (gen, path)`，`gen` 由 UI 在切歌那一刻确定。解码线程若自己读 `shared.gen`，快速连点两首时先到的那首会读到最新值、判等成立、整首放完（表现为"按了两次下一首却先听完中间那首"）。
- **设备丢失自动恢复**：`err_fn` 只置 `stream_dead`，UI 线程每帧看到就调 `Output::rebuild()`——重新枚举默认设备、按新设备采样率重建流、同步 `out_rate/out_ch`。环与进度都不动，用户最多听到一次极短断音；没有可用设备时保持 false，下一帧继续重试。
- 支持格式（symphonia 0.5 能解的）：`flac` / `mp3` / `m4a` / `mp4` / `aac` / `wav` / `ogg` / `oga`。**Opus 不支持**（symphonia 0.5/0.6 都没有解码器），所以 `is_supported` 不收 `.opus`——宁可扫描时跳过，也不要"能选但没声"。

### 7.5 封面管线

- 两个尺寸：`COVER_PX=160`（底栏 / 沉浸 / 专辑页）、`THUMB_PX=40`（列表行）。
- 唯一创建/释放入口：`State::sync_covers`。收 `CoverDone` → 按 `want` 决定去留 → 超上限淘汰 → 限流派活。
- `want` 每帧由 `app::want_set(&State, &Layout)` 重算：hero = 当前专辑 + 专辑页；thumb = 可见行 ± 2 行。
- 滚动未停不派活（`scroll_list` 与目标差 > 0.5 时 return）。
- 解码走 WIC `BitmapScaler` 直接出目标尺寸；磁盘缓存键含 `(path, offset, len, fsize, px)`。

### 7.6 扫描

- `scan.rs` 只做纯函数：遍历 → 元数据 → 与缓存比对 → 产出新增/修改/删除计划。
- 进度与取消是原子量，UI 每 120ms 读一次（ticker 只脏标题条）。
- 扫描期间不重排列表、不重算行表，结束后一次性 `rebuild_albums` + 重建行表。

### 7.7 持久化

- `config.json` 手写 JSON + 原子写（临时文件 + rename）；损坏时回退默认值并保留副本。
- 保存项：窗口盒/最大化、主题（深浅 + 方案 id）、音量、播放模式、关闭行为、文件夹、歌单、队列、播放统计。
- `scan.bin`（SCN3）存曲库缓存：路径、mtime、大小、标签、封面偏移。

---

## 8. 关键机制与已知陷阱

1. **按钮 id 唯一**：只在 `ui/ids.rs` 定义，调用点禁止裸数字。历史事故：底栏「更多」复用歌单页 40/41/43，点菜单项变成"新建歌单"、点菜单外关不掉，整窗点击被覆盖层吞掉（"点一下就卡死"）。
2. **弹层按自己的开关补画**，并加进 `OnPaint` 的 `full` 条件；否则局部重绘会把它擦掉、下一帧再画回来，肉眼就是闪。
3. **关闭 = 隐藏到托盘**：`WM_HIDE_TRAY` 在窗口过程里直接完成隐藏；托盘不可用时主循环退化为最小化到任务栏。迷你窗已删除，不要加回来。
4. **图标只走字体**：`draw_icon` 是唯一入口；字体探测必须读回族名；不要用 `DrawLine` 拼图标。
5. **音频回调不等锁**：只用 SPSC 环；读指针只有回调能写；UI 与解码线程都不许直接清空环。
6. **封面只有一个入口**：`sync_covers`。绕过它直接 `Cover::new` 就无法被 `want` 淘汰，内存会无界增长。
7. **ticker 不要自激**：`OnPaint` 里不 `wake()`，否则"重绘 → 唤醒 → 重绘"满帧空转。空闲留 250ms 兜底，防动作改状态时刚好错过唤醒。
8. **悬停按面板精确重绘**：鼠标扫过底栏不该重绘整张列表；`bar_panel` 现在只罩底栏本身。
9. **绘制不改状态**：所有 `draw_*` 只读；状态推进只走 `step_anim` 与事件处理。
10. **文字走 GDI**：`SetTextRenderingHint` 只对 GDI+ `DrawString` 生效，本项目不用它；为了"开 ClearType"而换文字栈是负收益。
11. **侧栏纯文字**：40px 行高里再塞 16px 图标会挤；要加图标先改行高与留白，再改文档。
12. **进度与时间同源**：都读 `shown_elapsed_ms`；分别算会出现"进度 40%、时间 38%"。
13. **行悬停底色让出右侧 24px**：否则会横穿 A-Z 字母与滚动条。
14. **无封面行不画占位块**：浅色下几乎看不见、深色下是一块突兀灰方块，两套主题观感直接分叉。
15. **搜索占位提示自绘**：`EM_SETCUEBANNER` 的颜色由系统按前台色算，深色底上必然发暗；现在由顶栏在 `EDIT` 为空且未聚焦时画。
16. **A-Z 与滚动条分居**：A-Z 右缘 24、滚动条 6，两者至少留 10px，否则视觉上黏成一条。
17. **布局断言**：`layout.rs` 的单测会检查控制行同基线、行宽、A-Z 槽位；改几何必须先跑它。
18. **增量重绘必须先 `bg_fill`**：`paint_panels` 里底栏曾是"直接叠画"，进度线越叠越黑、标题被反复描边，悬浮时表现为"底栏一直闪 + 字一粗一细"。新面板走 `clip_panel` 后第一件事就是铺底色。
19. **seek 后进度不能回弹**：松手即 seek，但解码器跳到新位置有延迟；`prog_prev` 要保留并用 `prog_hold_until`（700ms）顶住，只在实际位置接近落点后才交给实时时钟。
20. **搜索焦点要主动收**：画布不参与焦点竞争，`EDIT` 会一直握着焦点、高亮框不消失；鼠标按下时若落在搜索框外，显式 `SetFocus` 回主窗口。

---

## 9. 代码地图（想改 X 去哪）

| 想改 | 去哪 |
|---|---|
| 窗口样式 / 消息 / 圆角 / DPI / 节流 | `main.rs`（`set_dwm_border`、`disable_power_throttling`、`wnd_proc`） |
| 托盘 / 媒体键 | `tray.rs` |
| 布局尺寸（顶栏 / 侧栏 / 底栏 / 行高 / 列宽） | `layout.rs` |
| 颜色 / 字号 / 圆角 / 画刷 | `theme.rs` |
| 文本 / 圆角矩形 / 图标 / 字体缓存 | `render/gfx.rs`（`draw_icon`） |
| 阴影 | `render/elevate.rs` |
| 绘制顺序 / 脏矩形 | `render/mod.rs` |
| 封面解码与缓存 | `render/cover.rs` + `state.rs::sync_covers` + `app.rs::want_set` |
| 顶栏 / 搜索 | `ui/top_bar.rs` + `search_edit.rs` |
| 侧栏导航 / 文件夹 | `ui/sidebar.rs` |
| 底栏 | `ui/player_bar.rs` |
| 列表行 | `ui/list.rs` |
| 歌曲表 / 专辑列表 / 队列页 | `ui/library.rs` |
| 库头 / 空态 / A-Z / 定位 / 命中 | `ui/content.rs` |
| 沉浸页 | `ui/immersive.rs` |
| 设置页 | `ui/settings.rs` |
| 歌单 / 歌手 / 搜索页 | `ui/playlists.rs` / `ui/search.rs`（歌手页复用 `ui/library.rs`） |
| 队列弹窗 / 右键菜单 / 确认框 / 多选条 | `ui/queue.rs` / `ui/ctx.rs` / `ui/confirm.rs` / `ui/selbar.rs` |
| 图标键悬浮提示 / 进度拖拽时间卡片 | `ui/tip.rs` + `layout.rs::tip_card` + `main.rs::refresh_tip` |
| 滚动条 | `ui/scroll.rs` |
| 命中协调顺序 | `ui/mod.rs::hit_test` |
| 按钮 id / 图标码位 | `ui/ids.rs` / `ui/icons.rs` |
| 数据模型 / 队列 / 歌单 / 排序 | `state.rs` |
| 播放控制 / 扫描编排 | `app.rs` |
| 音频 / 环 / 重采样 | `audio/`（mod/conv/decoder/output）/ `audio_ring.rs` |
| 重绘节拍 / 动效 | `ticker.rs` / `anim.rs` |
| 扫描 / 缓存文件 / 元数据 / 歌词 / 拼音 | `scan.rs` / `scan_cache.rs` / `flac.rs` / `lyrics.rs` / `pinyin.rs` |
| 配置读写 | `config.rs` |
| 内存观测 | `mem.rs` |

---

## 10. 现状、路线与技术债

### 10.1 判定口径

- "已完成"= 代码落地 + `cargo check` 0/0 + 相关单测；**不等于实机通过**。
- "待实机"= 代码与单测过，维护者尚未在真机验证。
- 实机问题以复现步骤 + 现象 + 日志（`underruns`、`[mem]`）为准，不接受"感觉卡"。

### 10.2 已完成（待实机）

| 项 | 内容 |
|---|---|
| 扁平化 UI | 去面板底色/描边/渐变/胶囊；顶栏 64；侧栏 220 纯文字；底栏 80 贴底；列表 56 + 40px 封面；A-Z 悬浮；滚动条 6px |
| 图标字体化 | `draw_icon` + Fluent/MDL2 降级；删除全部几何图标函数 |
| 音频 | SPSC 无锁环、按时长定容、欠载 4ms 淡出、关 EcoQoS、解码线程 AboveNormal |
| CPU | ticker 事件驱动；隐藏/最小化不重绘；悬停按面板重绘 |
| 功能收敛 | 删除宫格、迷你窗、侧栏图标、底栏「更多」、底栏沉浸键 |
| 内存 | 双尺寸封面缓存（160×3 / 40×240）；启动缓存消费式转换 |

### 10.3 技术债

| 编号 | 内容 | 影响 |
|---|---|---|
| P1-4 | `state.rs` 反向依赖 `render::cover` 与 `main::edit_set_text` | domain 层不纯；封面类型搬出后 `state` 可单测 |
| P2-1 | ~~`main.rs` 事件循环集中在一个闭包里~~ | 已拆 `event/`（click / press / motion / keys），`main.rs` 834 行 |
| P2-2 | 无 DPI 缩放（125% / 150% 下几何与字号仍按 96 DPI 算） | 高分屏文字与图标偏小 |
| P2-3 | 无 Opus / APE / WMA | symphonia 不支持 APE/WMA；Opus 需加 feature |

### 10.4 路线

| 优先级 | 项 | 完成标准 |
|---|---|---|
| P0 | 实机验收（内存 / CPU / 音频 / 圆角 / 缩放） | §11 全项通过，数字留档 |
| P1 | `State` 与 `render::cover` 解耦 | `state.rs` 不再 `use crate::render::*` |
| P1 | DPI 缩放 | 125% / 150% 下布局与字号按 DPI 折算，图标不模糊 |
| P2 | ~~`main.rs` 事件循环拆 `event.rs`~~ | 已完成：单文件 834 行，事件按输入类型分文件 |
| P2 | 解码格式扩展 | 以 symphonia 实际支持为准，不引外部解码器 |

### 10.5 明确不采纳

| 方案 | 原因 |
|---|---|
| 拆 domain / application / audio / library / persistence / ui / render / platform 八个顶层目录 | 1.3 万行单人项目，收益低于改动成本；边界靠 §2.1 守 |
| 恢复宫格视图 / 迷你窗 / 底栏「更多」/ 侧栏图标 | 已按维护者要求删除；恢复需单独立项 |
| 内存硬压到 10MB 以下 | 后备缓冲 + 曲库已占大头，再压只能牺牲封面或列表体验 |
| 全套文字改 GDI+ `DrawString` | 要重写字体/度量/省略缓存，掉帧风险高，锐利度收益为零 |
| 引入第三方 UI 框架 / 无锁 crate | 保持零运行时依赖；无锁环自研且可单测 |

---

## 11. 验收清单

**视觉**

1. 深/浅各看一次：顶栏、侧栏、表头、列表、底栏、设置页、沉浸页。
2. 无嵌套底色、无多余描边、无投影脏边；分区只靠留白与 1px 线。
3. 列表滚到顶/底：无越界绘制、末行完整、表头不被压、序号连续。
4. 有封面/无封面行左缘对齐；无封面行不出现灰色占位块。
5. A-Z 不压滚动条、不被定位键遮挡；当前字母可辨。
6. 底栏：进度线 2px、平时不显示时间、拖拽卡片的时间与进度一致、传输组间距均衡、播放钮居中。
7. Win11 四角为系统圆角、Win10 为系统直角，窗口无白边/黑边。

**交互**

8. 右键菜单（播放 / 下一首 / 复制标题）、列表单击双击、专辑页返回。
9. 侧栏五项 + 播放队列 + 文件夹折叠；顶栏设置键进设置。
10. 多选条、队列弹窗、歌单三页、搜索、A-Z 跳转、定位当前曲。
11. 关闭：默认隐藏到托盘并继续播放；设置改「每次询问 / 直接退出」后行为一致。
12. 托盘：显示、播放暂停、上一首、下一首、退出；媒体键可控。

**状态与数据**

13. 关窗再开：窗口盒、主题、音量、播放模式、文件夹折叠、歌单、队列全部还原。
14. 重扫：新增/修改/删除同步；扫描中可取消，界面不冻结。

**性能与内存**

15. 内存：1200×800 常态 ≤15MB、峰值 <20MB（`measure.ps1` + 任务管理器）。
16. CPU：暂停空闲 ≈0；前台播放 <3%；隐藏播放 <1%。
17. 滚动：连续滚 30 秒不掉帧，封面不闪灰块。
18. 音频：隐藏播放 30 分钟无爆音，退出 `underruns` 不显著增长；192k FLAC 与 5.1 设备各一次。
19. 图标：125% / 150% 下锐利无锯齿；Win10 不出现豆腐块。

---

## 12. 历史决策

| 决策 | 原因 |
|---|---|
| 全自绘 + 原生 EDIT 搜索框 | 视觉可控；EDIT 提供输入法、选择、光标，自绘输入框是负收益 |
| 内存改为硬指标（峰值 <20MB、常态 ≤15MB，1200×800） | 2026-12 起执行：先保证数字，再要求每 MB 有归属 |
| 图标全面字体化 | 字体图标在 100%–200% 缩放下都锐利，代码只剩一个入口 |
| 音频回调用零依赖 SPSC 无锁环 | 回调"绝不等锁"；只做单生产者单消费者定长环，配双线程单测 |
| 封面分 160 / 40 两个尺寸 | 拿 160 缩放到 40，一屏 12 张就多 1.2MB，滚动很快吃穿预算 |
| 删除宫格 / 迷你窗 / 底栏「更多」/ 侧栏图标 | 维护者判定鸡肋；底栏「更多」还有 id 撞号导致整窗卡死的缺陷 |
| 关闭默认隐藏到托盘 | 音乐的关闭语义是"继续放"，不是"退出" |
| 列表行封面加回（40px 独立缓存） | 纯文字列表过于干瘪；独立解码保证内存不失控 |
| 只保留深/浅两色、删掉配色方案 | 用户要统一布局样式，彩色方案与扁平化中性色冲突 |
| 删除曲目打槽位标记，不重排下标 | 队列与选中保存的是下标，重排会串行 |

---

## 13. 与 Agent 协作的交付格式

1. **方案**：需求理解 / 影响面 / 修改计划 / 风险，四段。
2. **代码**：按 §1 铁律与 §2 规范；只改列出的文件。
3. **验证**：贴 `cargo check`、`cargo clippy`、`cargo test`、`cargo build --release` 的真实尾部与退出码。
4. **diff 摘要**：文件 → 改了什么 → 为什么（表格）。
5. **未做 / 遗留**：明确列出没做的事与原因，不许留"应该没问题"。
6. **实机清单**：需要维护者验证的项，按 §11 编号列出。

---

## 14. 排查手册

### 14.1 界面不刷新 / 闪烁

| 症状 | 先查 |
|---|---|
| 局部重绘后弹层消失又出现 | 该弹层是否在自己的开关下补画、是否进了 `full` 条件（§8-2） |
| 鼠标移动时整窗重绘 | `MouseMove` 是否三块面板全 `Invalidate`（§8-8） |
| 隐藏后 CPU 仍高 | ticker 的 `visible` 是否同时判了 `IsIconic` 与 `tray::is_hidden` |
| 进度条跳动 / 时间不动 | 是否都走 `shown_elapsed_ms`；`out_rate × out_ch` 是否用对 |

### 14.2 点击无反应 / 点错东西

| 症状 | 先查 |
|---|---|
| 点一下整窗不能操作 | 是否有覆盖层吞点击且关不掉（历史：底栏「更多」） |
| 点 A 触发 B | `ui/ids.rs` 是否撞号；`hit_test` 顺序是否被前面的面板先截住 |
| 点空白也触发按钮 | 命中半径是否过大；是否忘了 `return` 让后面的分支继续跑 |

### 14.3 内存 / 性能

| 症状 | 先查 |
|---|---|
| 内存随滚动上涨 | 是否有缓存绕过 `sync_covers`；`want` 是否每帧重算；`failed` 是否被清空重试 |
| 启动峰值高 | 扫描缓存是否整表复制（应消费式转换）；封面是否在启动就派活 |
| 滚动掉帧 | 滚动中是否仍在派解码任务；是否每帧重建行表 |

### 14.4 音频

| 症状 | 先查 |
|---|---|
| 托盘后台偶发"咔" | `[audio] underruns` 是否增长；`capacity_for` 是否按设备；EcoQoS 是否被组策略重新打开 |
| 切歌瞬间爆音 | 回调是否在 `gen` 变化时清环 + 淡入 |
| seek 后先响旧位置 | `seek()` 是否只写 `seek_req` + `flush_epoch`；回调是否消费了 epoch |
| 一直 0 秒 / 秒数跳变 | `elapsed_ms` 是否写死 44_100 |

### 14.5 扫描 / 数据

| 症状 | 先查 |
|---|---|
| 重扫后曲目翻倍 | `scan_cache` 的 key 是否含路径规范化；是否两个根目录互相包含 |
| 封面错位 | `album_idx` 是否在 `rebuild_albums` 后失效；缓存 key 是否用了旧下标 |
| 歌单丢失 | 配置写入是否原子；退出路径是否调用了 `save()` |
