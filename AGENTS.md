# RustPlayer 开发规范（唯一主文档）

> 本文件是**本仓库唯一的开发文档**，覆盖更新，不再另建 docs 副本。
> `README.md` 只面向使用者（是什么 / 怎么跑 / 怎么操作），不承载任何开发约定；**两者冲突时以本文为准**。
> 版本 `0.1.0`（未发布）。Windows 本地音乐播放器，支持 FLAC / MP3 / M4A（AAC + ALAC）/ AAC / WAV / OGG Vorbis，Rust + Win32 + GDI+ 全自绘，无第三方 UI 框架。

---

## 目录

| 节 | 内容 | 什么时候读 |
|---|---|---|
| §0 | **三十秒接手**（项目现状 + 先读什么） | **新会话第一件事** |
| §1 | 铁律（不可协商）+ §1.1 任务卡硬需求 | **每次动手前** |
| §2 | 开发规范与编码约定（分层 / 命名 / 样式 / 四条军规 / checklist） | 写任何代码前 |
| §3 | 目录与文件组织规则 | 新建文件 / 拆模块前 |
| §4 | 构建与验证（谁执行哪条命令） | 每次交付前 |
| §5 | 提交流程与代码审查 | 提交 / 合并前 |
| §6 | 文档更新与维护责任 | 改完功能后 |
| §7 | 架构要点（分层 / 线程 / 绘制 / 数据 / 音频） | 不熟悉某块时 |
| §8 | 关键机制与踩坑史 | 遇到"代码没错但没效果"时 |
| §9 | 代码地图（想改 X 去哪） | 定位文件时 |
| §10 | 状态与路线图（当前状态 / 待办 / 技术债 / 归档） | 不知道做什么时 |
| §11 | 验收清单 | 交付前 |
| §12 | 历史决策（不要推翻） | 想改设计时 |
| §13 | 与 Agent 协作的交付格式 | 交付时 |
| §14 | 排查手册（闪退 / 白屏 / 不重绘 / 文字被盖 / 位置偏） | 出 bug 时 |

---

## 0. 三十秒接手

**这是什么**：单人维护的 Windows 本地音乐播放器。全部界面用 GDI/GDI+ 自绘（不用 egui/tao/tauri），搜索框是原生 `EDIT` 子窗口，配置是手写 JSON，曲库启动全量扫描。

**现在到哪一步**（2026-11-29）：
- 播放闭环完整：多格式解码、按声卡自适应采样率/声道、播完自动续播、进度拖拽 seek、歌词与进度同源。
- 库管理完整：多文件夹扫描、专辑聚合、歌手列表、A-Z（中文按拼音）、搜索、播放队列（快照语义 + 重启恢复 + 拖拽重排）。
- 界面：深浅两套主题、列表/宫格、沉浸页、右键菜单、悬浮底栏。
- 已知未做：多选批量、统计页、迷你窗、托盘/媒体键、DPI 缩放；APE/WMA/Opus 无解码器。
- 质量状态：`cargo check` 0 error 0 warning；**部分批次只过了编译，没做过实机验收**（见 §10.1）。

**先读这四节**：§1 铁律 → §2 规范 → §9 地图 → §10 状态与路线。
**改代码前必看**：§2.4 四条军规、§7.3 数据模型、§8 踩坑史。

**当前禁区**：不动 `.workbuddy/`、`target/`、`test_flac100/`（2.6G 测试音频）；不改版本号；不新增依赖（除非维护者点头）。

---

## 1. 铁律（违反一次即驳回）

| # | 规则 | 说明 |
|---|---|---|
| 1 | **构建与运行由 Agent 自跑（2026-11-29 起授权）** | 维护者已授权 Agent 自行执行 `cargo check` 与 `cargo build`（debug）；**`cargo run --release` 的实机验收由维护者做**。每次执行必须回传真实输出尾部（含全部 error/warning）与退出码，见 §1.1 H4 |
| 2 | **不改版本号** | `Cargo.toml` / `Cargo.lock` 的 `version`、任何 tag，只有明确要求才能动 |
| 3 | **`audio.rs` / `flac.rs` / `lyrics.rs` 零 UI、零 GDI 依赖** | 只允许 std / cpal / symphonia。出现 `use crate::ui` 或 `use winapi::um::wingdi` 即破坏架构红线 |
| 4 | **不顺手重构** | 只改与当前任务直接相关的行；不重排函数、不批量改名、不调格式。大规模重构需要明确授权（如"整理代码库"） |
| 5 | **不动这些目录/文件** | `.workbuddy/`（项目记忆）、`target/`、`test_flac100/`（2.6G 测试音频） |
| 6 | **一次提交只做一件事** | 功能、重构、格式化必须分开；混合补丁无法 review |
| 7 | **先方案、后代码（默认）** | 除维护者明确说"直接改 / 立即修改 / 开始写代码 / 都可以"外，任何优化、重构、Bug 修复都**先只输出文字方案**：现象与根因、可选方案与取舍、分步实施、验收标准、风险与待确认项；确认后才动代码 |

### 1.1 任务卡硬需求（与 §1 同级）

| # | 要求 | 违反表现 |
|---|---|---|
| H1 | 先输出「需求理解 / 影响面 / 修改计划」，等确认后再改代码 | 不说明就甩 patch |
| H2 | 只改任务卡列出的文件 / 模块；**禁止**无关重构、格式化、重命名、新增依赖 | diff 里出现"顺手"改的行 |
| H3 | 每次修改给出 **diff 摘要**（文件 → 改了什么 → 为什么） | 只说"改好了" |
| H4 | 执行验证命令，回传**真实输出与退出码** | 编造"测试通过"、只贴结论 |
| H5 | 验证未通过**不得**声称完成；连续两轮失败必须暂停并输出分析 | 反复试错、不报告失败 |
| H6 | 不碰 CI/CD、不操作生产环境、不读取密钥 | 任何一条即事故 |
| H7 | 影响面扩大或需求不明确，**立即提问**，不得自行扩权 | 默默加需求 / 改别的模块 |

**冲突解释（按此执行，不要自行换一种解释）**：
- H1 = §1-7 的强化版；H2 = §1-4 的强化版；H7 是两者的兜底。
- **§1-1 与 H4 的关系**：Agent 可以自己跑 `cargo check` / `cargo build`，这是维护者 2026-11-29 的明确授权；但**不得代替维护者做 `cargo run --release` 的验收结论**，也不得声称"实机没问题"。
- 任务卡给了具体测试命令 → 跑那条，原样回传；没给 → 跑 `cargo check` 并回传退出码，不自己发明别的测试。
- H6 是红线：涉及 `.github/`、部署 / 发布脚本、`.env` 或凭据文件时，先停下提问。

---

## 2. 开发规范与编码约定

### 2.1 分层与依赖方向（硬约束）

```
main.rs（窗口 / 消息 / 全局静态）
   ├── ui/*        命中测试 + 绘制（只读 State，除少数显式标注的例外）
   ├── render/*    整帧合成 / GDI+ 绑定 / 字形 / 封面线程
   ├── state.rs    数据 + 视图 + 队列 + 缓存      layout.rs 矩形    theme.rs 配色
   ├── app.rs      动作 / 扫描 / 播放控制          config.rs 持久化
   └── flac.rs（std + symphonia 元数据）  lyrics.rs（纯 std）  audio.rs（cpal + symphonia）
```

- 依赖**单向向下**。下层不得 `use` 上层；`state ↔ app` 也不许互相引用（公共逻辑放 `state.rs`，`app.rs` 只做动作编排）。
- 需要 GDI/GDI+ 的代码一律进 `render/`；`flac/lyrics/audio` 里出现绘制调用是设计错误。
- 跨模块调用 `main.rs` 的自由函数（如 `l_hwnd()`）必须 `pub(crate)`，调用方 `use crate::xxx`。
- 唯一被允许的"绘制函数改进 State"是**已消灭的历史债**：`draw_immersive` 现在收 `&State`，歌词滚动在 `State::step_anim` 里推进。新代码不得再往绘制里塞状态写入。

### 2.2 命名约定

| 类别 | 规则 | 示例 |
|---|---|---|
| 模块 / 文件 | 小写下划线，按职责单数命名 | `player_bar.rs`、`elevate.rs` |
| 绘制函数 | `draw_<区域或对象>` | `draw_sidebar`、`draw_table_header` |
| 命中函数 | `hit_<同一区域>`；与 `draw_*` 同前缀便于配对检索 | `content::hit_rows` ↔ `draw_table` |
| 布局锚点 | 返回中心点用 `*_c()`，返回 `RECT` 用 `*_rect()` / `*_btn()` | `play_c()`、`sort_btn()` |
| 字形 | `glyph_<语义>`，不按形状命名 | `glyph_shuffle` 而非 `glyph_two_lines` |
| 颜色 | GDI 用 `c_*`（COLORREF），GDI+ 用 `g_*` / `ga()` | `c_text()`、`g_accent()` |
| 布尔 | 肯定式，禁止 `not_*` / `no_*` | `hover` 而非 `not_hover` |
| 状态字段 | 名词，不带类型后缀 | `queue_open`、`hover_btn` |
| 视图 | `View::<单数>` 表示"某一项的详情页"，`View::<复数>` 表示总览 | `View::Artist(i)` / `View::Artists` |

### 2.3 样式规范（单一出口，不要在调用处重复发明）

| 维度 | 规范 | 唯一出口 |
|---|---|---|
| 颜色 | 只从 `theme.rs` 取：`c_*`（GDI 文字）/ `g_*`（GDI+ 描边填充）/ `hov(a)`（ink 叠层，a=8~38）/ `ga(a, th().xxx)` | `theme.rs` |
| 字号 | 六档 `theme::scale`：`F_XS=11`（次要/表头）、`F_SM=12`、`F_MD=13`（正文/行标题）、`F_LG=15`、`F_XL=20`、`F_XXL=28`（页面大标题）。**下限 11** | `theme::scale` |
| 字重 | `W_REG=400` / `W_MED=500` / `W_SEMI=600` / `W_BOLD=700`；Apple 用 Medium 最多，标题才上 600/700 | `theme::scale` |
| 圆角 | 四档 `R_SM=6 / R_MD=8 / R_LG=12 / R_XL=16`；胶囊 = 高度的一半；行与卡片 8；封面 12。**不要出现 7/9/10/14/15 这类中间值** | `theme::scale` |
| 间距 | 4pt 基准、8pt 网格：`S1..S6 = 4/8/12/16/24/32`（`theme::scale`）；安全边距 24；组间 24/32 | `layout.rs` |
| 图标 | 统一空心细描边：`icon_pen_line`（0.10·s，下限 1.4px，圆头圆角）；实心只允许播放钮 | `render/gfx.rs` |
| 命中区 | ≥40×40（播放钮 42）；圆形命中用于图标，矩形用于列表行 | `ui/*::hit_*` |
| 悬停底盘 | 32×32 r8 走 `icon_slab`；列表行走 `row_backdrop` / `TrackRow` | `player_bar.rs` / `ui/list.rs` |

#### 2.3.1 色板（对标 LyciaMusic / Apple Music 的冷中性体系）

浅色是**冷灰**不是暖米：暖米 + 白卡片会显得"温馨"，冷灰 + 白卡片才是"专业"。

| 角色 | 深色 | 浅色 | 用途 |
|---|---|---|---|
| `page` | `#101012` | **`#F5F5F7`** | 窗口底、内容区底 |
| `side` | `#17171B` | **`#FAFAFC`** | 侧栏面板 |
| `bar` | `#1C1C21` | `#FFFFFF` | 悬浮底栏、卡片 |
| `menu` | `#25252C` | `#FFFFFF` | 弹层 |
| `text` | `#F2F2F5` | **`#1D1D1F`** | 主文字、行标题 |
| `text2` | `#D6D6DC` | `#333333` | 次级正文 |
| `dim` | `#9A9AA4` | **`#6E6E73`** | 次要信息、未选中导航 |
| `mute` | `#6A6A74` | `#8E8E93` | 第三级、表头 |
| `faint` | `#52525C` | **`#AEAEB2`** | 序号、计数、占位 |
| `accent` | **`#FF5C72`** | **`#E83B50`** | 主操作 / 当前选中 / 进度 |
| 分隔线 | `hov(10)` | `#E5E5EA` | 面板描边、分组线 |

原则：**强调色只用于「主操作、当前选中、进度」三处**。曲目时长、行尾图标、表头一律中性色。

#### 2.3.2 组件规格（1:1 对标的基准值）

| 组件 | 规格 |
|---|---|
| 顶栏 | 高 **56**；左侧 `● RustPlayer` 13/600；搜索胶囊 300×26 全圆（聚焦/悬停多一圈 2px 淡 accent 环） |
| 侧栏 | 宽 **208**；行高 32、缩进 10、圆角 8；图标 16 + 间距 8 + 文字 13 |
| 内容标题 | 20 / 700 |
| 表头 | 高 34，11 / 500，`faint` |
| 列表行 | 高 **60**；行内缩略图 **40** 圆角 8；标题 **15/600**、副列 **12/500**；行底 1px `hov(7)` 分隔 |
| 宫格卡片 | 封面 160–180 圆角 12；标题 13/500、副 11/400 |
| **悬浮底栏** | 高 **64**、左右各留 10、底部留 16、圆角 = 高/2（药丸）；封面 44 圆角 8；曲名 13/600 |
| 菜单项 | 高 34、圆角 8 |
| iOS 开关 | 46×26、圆点 22 |
| 设置卡片 | 行高 56、圆角 12；名称 14/500、副 11/400 |

#### 2.3.3 交互

| 交互 | 规范 |
|---|---|
| 悬停 | `control_fill`：静息无底 / 悬停 20 / 按下 30；列表行走 `row_backdrop` 四级权重 |
| 滚动 | 滚轮**立即到位**（不做缓动）；缓动只留给滚动条拖拽与 A-Z 跳转 |
| 选中行 | 淡 accent 底（30 alpha）+ 标题变 accent |
| 已舍弃 | 真毛玻璃（用分层纯色模拟）、路由过渡动画、卡片缩放动效、内嵌字体（用系统 Segoe UI） |

### 2.4 四条军规（前三条是历史事故，第四条是 2026-11-29 闪退事故）

1. **绘制与命中必须用同一个 `Layout` 和同一份 `State`**。禁止在绘制函数里写魔法坐标；矩形一律从 `layout.rs` 取（图标内部比例除外）。
2. **裁剪必须成对，且用 save/restore**。GDI+ 侧 `GdipSaveGraphics` / `GdipRestoreGraphics`（禁止 `GdipResetClip` 清掉调用方裁剪）；GDI 文字侧 `clip_push` / `clip_pop` 成对（`TextOutW` 不认 GDI+ 裁剪）。主区视口统一走 `ui/scroll.rs::main_clip`。
3. **绘制顺序 = Z 序**。弹层最后画，且**绘制顺序必须与 `hit_test` 的询问顺序一致**：

   | 层（从高到低） | 绘制位置 | 命中位置 |
   |---|---|---|
   | 右键菜单 `ctx` | `render::paint_all` 末尾 | `hit_test` 第一段（`btn` 50+i / 54 / 55） |
   | 播放队列弹窗 | 菜单之前 | 第二段（内部命中，否则 `btn=34`） |
   | 沉浸页 | 整页覆盖 | 第三段（标题条优先，再 `immersive::hit`） |
   | 排序下拉 | 底栏之后 | `content::hit_toolbar` 里的 `menu` 分支 |
   | 标题条 / 底栏 / 侧栏 / 主区 | 常规顺序 | 依次询问，先截住先返回 |

   顺序不能"优化"成按矩形互斥派发 —— 底栏是覆盖式写入（封面命中后会被传输按钮覆盖），搜索结果 / 设置页 / A-Z 是互斥提前返回。
4. **空字符串绝不能进 GDI 文本函数**。`s.encode_utf16().collect::<Vec<u16>>()` 为空时 `as_ptr()` 是悬垂指针（0x2），`TextOutW` / `DrawTextW` / `GetTextExtentPoint32W` 即使 `cch=0` 也会碰它 → 进程在 `USER32.dll` 里以 `0xC000041D` 退出。`gfx::text` / `text_center_y` / `text_w` 已在开头判 `is_empty()` 早退；**新写的文本原语必须照做**，调用处不用再各自判空。

### 2.5 资源与生命周期

- GDI/GDI+ 对象（pen / brush / path / bitmap）创建后必须释放；同一函数内成对写，不要指望 GC。
- **例外：缓存里的对象不许 Delete**。`gfx::solid_fill`（GDI+ 画刷）、`gfx::gdi_brush`（GDI 画刷）、`font_for`（字体）返回的都是缓存持有的句柄，调用方不得释放；pen / path 仍由调用方成对 `GdipDeletePen` / `GdipDeletePath`。
- 长生命周期缓存（阴影九宫格、封面、`ImmBg`、`font_for`、量测/省略缓存）必须有明确的失效或清空规则；`State` 里的派生缓存一律在 `refresh_order` 里重建。
- `State` 不是 `Send`（含 `Rc`），只在 UI 线程访问；跨线程只传路径或原子量。

### 2.6 禁止事项清单

- ❌ 在 `ui/` 里直接 `GdipCreatePen1(c_text(), …)` —— GDI+ 要 ARGB，用 `g_text()`。
- ❌ 在 `draw_*` 里写死行高 / 列宽 / 边距。
- ❌ 在 paint 流程中 `borrow_mut()` 改状态（用原子标志交给下一帧消费；已有的合法写法只有 OnPaint 里那几处标志消费）。
- ❌ 新增依赖（当前只有 symphonia / cpal / native-windows-gui / winapi / winresource）。
- ❌ 删除或改写历史决策（§12）而不说明原因。
- ❌ 提交 `target/`、`.workbuddy/`、测试音频。
- ❌ 用 `index * row_h` 算行位置（歌手分组后行高不统一，必须走 `rows` / `row_at` / `row_y`）。

### 2.7 两个 checklist（照着勾，别靠记忆）

**新增一个页面（视图）**：

1. `state.rs`：`View` 加变体 → `refresh_order` 给它算 `order` → `uses_grid` / `rebuild_rows` 的 `grouped` / `rebuild_az` / `has_visible` 逐个判断要不要排除。
2. `layout.rs`：加行表与按钮矩形（**不要**在 ui 里算坐标）。
3. `ui/<名字>.rs`：`draw_*` + `hit_*` 成对写；列表行优先复用 `ui/list.rs::track_row`。
4. `ui/mod.rs`：`mod` 声明（字母序）+ `hit_test` 按 Z 序插入。
5. `main.rs`：动作分支（按钮 id）+ State 字面量补新字段 + Esc 回退。
6. 滚动上限、空态文案、A-Z 可用性、搜索是否生效 —— 四项逐条确认。
7. 文档：§3.1 目录树、§3.3 规模表、§9 代码地图、§10.1 批次行。

**新增一个状态字段**：

1. `state.rs` 结构体加字段（写注释说明"谁维护它"）。
2. `main.rs` 的 `State { … }` 字面量补默认值。
3. 若它是派生值 → 挂进 `refresh_order`（或对应 rebuild）里重建。
4. 若它影响外观 → 检查是否需要进缓存 key（`ImmBg` / 封面 / 底栏）。
5. 若是点击态 → 加进 `HOVER_LEAVE` 的清理列表。

---

## 3. 目录与文件组织规则

### 3.1 目录结构

```
src/
  main.rs        入口、无边框窗口、frame_proc / canvas_proc / edit_proc、搜索框子控件、全局静态、事件总调度
  app.rs         扫描、加/删文件夹、播放控制、跨模块动作
  state.rs       State + 曲库模型 + 视图/排序/队列/搜索/封面缓存 + 派生表重建
  layout.rs      全部矩形与锚点（绘制与命中共用）+ 字号/间距之外的几何常量
  theme.rs       深浅两套主题、颜色助手
  config.rs      配置读写（手写 JSON，原子写入）
  flac.rs        曲库元数据（FLAC 手写 + 其余 symphonia）  ← 红线：零 UI/GDI
  lyrics.rs      LRC 解析                                ← 红线：仅 std
  pinyin.rs      GB2312 首字母（GetProcAddress 取 API）
  audio.rs       解码线程 + cpal 输出 + 音频时钟          ← 红线：仅 cpal/symphonia
  mem.rs         内存峰值打印与工作集收缩
  scan_cache.rs  扫描指纹缓存（`scan.bin`，仅在扫描期间驻留）
  tray.rs        系统托盘 + 全局媒体键（窗口过程只记动作，Notice 回流主循环）
  render/
    mod.rs       整帧/脏矩形合成、BackBuffer、面板裁剪
    gfx.rs       GDI+ 绑定、字体、文本、省略、画刷缓存、描边笔、字形、封面绘制
    elevate.rs   阴影唯一出口（九宫格贴图缓存）
    cover.rs     封面解码线程（WIC 缩放 + 磁盘缩略图缓存）
  ui/
    mod.rs       Hit 结构 + hit_test 协调器（**顺序即行为契约**）
    top_bar.rs   标题条、搜索胶囊、主题/沉浸/窗口按钮
    sidebar.rs   导航、文件夹、设置入口、统计
    content.rs   页面分派 + 库头 + 空态 + A-Z + 定位 + 全部命中函数
    library.rs   歌曲表 / 宫格 / 专辑列表 / 队列页（draw_track_list 按视图派发）
    search.rs    搜索结果页（`draw_search` / `hit_search`）
    settings.rs  设置页（文件夹增删 + 统计）
    playlists.rs 歌单总览 + `pl_pill` / `pl_head`（详情页与添加页复用）
    artists.rs   歌手总览页
    selbar.rs    多选浮动条（批量：下一首播放 / 加入队列 / 收藏 / 取消）
    list.rs      歌曲行（`TrackRow` / `RowIcon` / `row_backdrop`）—— 歌曲表与搜索页共用
    cards.rs     宫格卡片（阴影 / 光晕 / 封面 / 标题 / 歌手 / 悬停播放键）
    scroll.rs    视口裁剪 + 滚动条（滚动相关的唯一出口）
    ctx.rs       行右键菜单（绘制 + 命中 + 复制到剪贴板）
    player_bar.rs 底栏（实时进度、传输键、音量、模式）
    queue.rs     右下角播放队列弹窗（含拖拽重排与落点线）
    immersive.rs 沉浸页：模糊背景 + 歌词 + 页内命中
assets/icon.ico  仅图标资源（build.rs 编译进 PE）
```

> `ui/content.rs` 已经是"页面集合"，新增页面**不要再塞进去**：起 `ui/<新页面>.rs`，并在 §3.3 与 §9 登记。

### 3.2 新增文件放哪里（决策表）

| 我要加的东西 | 放哪 | 备注 |
|---|---|---|
| 新页面 / 新面板 | `ui/<名字>.rs` + 在 `ui/mod.rs` 声明 + 在 `hit_test` 里按 Z 序插入 | 同时补 `draw_*` 与 `hit_*`，缺一即半成品；照 §2.7 checklist 走 |
| 新绘制原语（线、路径、文字） | `render/gfx.rs` | 只做"画"，不读 `State`；文本原语必须判空（§2.4-4） |
| 新阴影 / 渐变 / 贴图缓存 | `render/` 下新文件，并在 `render/mod.rs` 声明 | 参考 `elevate.rs` 的按 key 懒缓存写法 |
| 新数据字段 / 派生缓存 | `state.rs` | 派生缓存必须在 `refresh_order` / `rebuild_album_order` / `rebuild_artists` / `rebuild_folders` 里重建 |
| 新几何锚点 | `layout.rs` | 命名见 §2.2；不要在 UI 里算坐标 |
| 新的配色 / 透明度 | `theme.rs` | 深浅两套都要给值 |
| 新的平台能力强绑定 | `main.rs` 顶部 extern 或 `render/gfx.rs` | 保持 extern 声明集中 |
| 纯算法（无 UI） | 根目录新模块（如 `pinyin.rs`） | 保持零 UI 依赖，可单测 |

### 3.3 模块规模与拆分规则

| 现状 | 行数 | 处理 |
|---|---|---|
| `main.rs` | 2340 | 只允许"新增平台绑定与事件分支"；不得再往 `WNDPROC` / 事件闭包里塞业务计算（拆窗口/画布见 §10.2） |
| `ui/content.rs` | 621 | 已拆出 `search` / `settings` / `playlists` / `artists`（`pub(crate) use` 保持对外 API 不变）；余 library 一族（`draw_table` / `draw_grid` / `draw_album_list` / `draw_queue_table`）待拆，见 §10.2 #1 |
| `ui/library.rs` | 534 | `draw_track_list` 派发 + `draw_table` / `draw_grid` / `draw_album_list` / `draw_queue_table` / `draw_table_header`（2026-12-01 从 content.rs 迁出） |
| `ui/search.rs` | 106 | 搜索结果页；依赖 `content::{draw_play_all, draw_table_header}` |
| `ui/settings.rs` | ~115 | 设置页；与行模型完全无关 |
| `ui/playlists.rs` | ~150 | 歌单总览 + `pl_pill` / `pl_head`（详情/添加页也用它俩） |
| `ui/artists.rs` | ~66 | 歌手总览；行表复用 `pl_row*` |
| `state.rs` | 1784 | 数据模型集中；新增字段前先确认不是派生值 |
| `ui/list.rs` | 179 | 歌曲行的唯一出口；加列只改这里 |
| `ui/cards.rs` | 65 | 宫格卡片的唯一出口 |
| `ui/scroll.rs` | ~30 | 视口裁剪与滚动条的唯一出口 |
| `ui/ctx.rs` | ~95 | 行右键菜单的唯一出口（加菜单项只改 `ITEMS` 与 `main.rs` 的 match） |
| `render/gfx.rs` | 848 | 字形已 18 个，超过 20 个时拆 `render/glyph.rs`（还剩 2 个余量） |

**什么时候才允许拆文件**：一次只拆一个，且该轮不夹带行为改动；拆完立刻 `cargo check` 到 0/0 再继续。检查点：`pub(crate)` 可见性够不够、`use` 路径是否全部更新、`mod` 声明层级对不对、`content.rs` 里对被拆函数的调用点是否改成新路径。

---

## 4. 构建与验证

```bash
cargo check                     # 每次改完必跑，交付标准 0 error 0 warning
cargo build                     # 需要实际跑程序复现/验证时
cargo run --release             # 维护者的实机验收，Agent 不代替下结论
cargo run --release -- "D:\Music\某目录"   # 追加曲库目录（会写回 config）
```

- 配置在 `%APPDATA%\RustPlayer\config.json`；想从零验证就删掉它（走默认值，曲库为空）。
- **PowerShell 坑**：`cargo` 的输出走 stderr，`2>&1` 会让 pwsh 抛 `NativeCommandError` 并把 `$LASTEXITCODE` 变 1。正确写法：`cargo check --color never *> check.log; "EXIT=$LASTEXITCODE"`，再读日志尾部；日志读完后删掉。
- 交付标准：`cargo check` **0 error 0 warning**。warning 是有意义的，不要用 `allow` 压掉。
- Agent 的静态自检（不替代编译）：函数名 grep 校验调用点、括号平衡、`use` 路径存在性、`impl Trait for X` 的方法不带 `pub(crate)`、新字段是否漏进 `State` 字面量。

---

## 5. 提交流程与代码审查

### 5.1 提交前（作者自查）

1. `cargo check` 干净（0 error 0 warning）。
2. 本轮改动**只做了一件事**，diff 里没有无关格式化。
3. 改绘制 → 命中是否同步（grep 对应 `hit_*`）；改布局 → 滚动上限/命中区是否同步。
4. 改状态字段 → 派生表是否重建、缓存 key 是否要更新、`HOVER_LEAVE` 是否要清理。
5. 文档：§3.1 / §3.3 / §9 / §10 / §12 是否已按 §6.2 更新。
6. 手工过 §11 验收清单里受影响的那几条（或明确写"未实机"）。

### 5.2 提交信息

```
<scope>: <做了什么>

<为什么 / 影响面，可选；超过 3 行才写>
```

- `scope` 用文件或领域：`ui/player_bar`、`render/gfx`、`state`、`docs`。
- 示例：`ui/sidebar: 计数与文字统一基线`、`render/gfx: 文本原语对空串早退`。
- 禁止：`fix bug`、`update`、`优化`（没有信息量）。

### 5.3 代码审查顺序（单人项目自查 / AI 评审）

| 顺序 | 看什么 | 判定 |
|---|---|---|
| 1 | 依赖红线 | 三个纯模块是否被污染；下层是否 `use` 了上层 |
| 2 | 绘制 ↔ 命中 ↔ 布局 三者是否同源 | 有魔法坐标 / 有一方漏改即打回 |
| 3 | 颜色空间 | GDI 用 `c_*`，GDI+ 用 `g_*`/`ga()`；混用会"代码对但屏幕空白" |
| 4 | 裁剪配对与 Z 序 | save/restore 成对；绘制顺序 = hit_test 顺序 |
| 5 | 资源释放 | pen/path/bitmap 成对删除；缓存句柄不许 Delete |
| 6 | 文本安全 | 所有文本入口是否都过了"空串早退" |
| 7 | 派生数据 | 新字段是不是派生值、有没有挂进 rebuild |
| 8 | 命名与重复 | 是否又复制了一份 `row_backdrop` / `icon_slab` / `main_clip` |
| 9 | 交互一致性 | 同一动作在底栏/工具栏/弹窗/右键菜单是否给同样反馈 |

### 5.4 分支与合并

- 单人维护：小改直接提交 `master`；**单轮改动 > 300 行或涉及拆文件**时先开分支，跑通 `cargo check` 再合并。
- 禁止 force-push `master`；禁止 `--amend` 已推送的提交。

---

## 6. 文档更新与维护责任

### 6.1 唯一文档原则

- **本文件是唯一开发文档**。不要再建 `docs/*.md` 分册；需要补充就在对应 § 里加小节（可检索优先）。
- `README.md` 只允许写"面向使用者的介绍 / 构建运行 / 配置格式 / 交互速查"；**任何开发约定、架构说明、待办清单都不得写进 README**。
- 唯一例外：`TODO.md` 是**任务跟踪文件**，只记录待办勾选与完成记录，不承载规范；规范冲突时一律以本文件为准。
- 代码注释里的文档引用一律指向 `AGENTS.md §x`。

### 6.2 什么时候必须更新本文档（触发式）

| 改动 | 必须更新 |
|---|---|
| 新模块 / 新文件 / 拆文件 | §3.1 目录结构、§3.3 规模表、§9 代码地图 |
| 新分层依赖或红线变化 | §2.1、§7 |
| 新的绘制/命中/缓存机制、新的崩溃或血泪教训 | §8 踩坑史；能升级为规则的同步进 §2.4 |
| 修完 §10.2 的一条 | §10.1 当前状态 + §10.4 归档一行 |
| 新增/删除依赖 | §2.6、§10.3、README 依赖表 |
| 新增历史决策 | §12 |
| 完成 `TODO.md` 中的任一条 | 同轮把 `- [ ]` 改 `- [x]`，并在「完成记录」追加日期与验收结论 |
| 新的排查方法 | §14 |

### 6.3 责任

- **维护者**：决定版本号、做 `cargo run --release` 的实机验收、最终接受/驳回、维护 §12 决策。
- **接手 Agent**：每轮交付时检查 §6.2 表格；改完代码不改文档视为未完成。不得写"已完成 ✅"这类无信息量的状态；**没实机验过的必须写"未实机"**。
- **待办状态由 `TODO.md` 独占**：完成一项就在同轮勾掉并写验收结论；§10.2 只维护"优先级 + 验收标准"，不重复维护勾选状态。
- **文档里的行号一律不写死**（重构后必然过时），改用「文件 + 函数名」定位。

---

## 7. 架构要点

### 7.1 线程模型

| 线程 | 拥有 | 通信 |
|---|---|---|
| UI 线程 | `Rc<RefCell<State>>`、所有 GDI/GDI+ 句柄 | 收 `CoverDone`、读 `Audio.shared` 原子量 |
| 封面线程 | WIC 解码 + 缩略图文件读写 | `Sender<CoverJob>` → `Receiver<CoverDone>` |
| 音频线程 | symphonia 解码器、环形缓冲 `Ring` | `Arc<Shared>`：`playing` / `volume` / `seek_req` / `elapsed` / `total_out` / `ended` + `Condvar` |

- 封面创建/释放只有 `State::sync_covers` 一个入口（每帧调用），离开视口的封面即时释放。
- 播放进度由 UI 每帧轮询原子量，不靠回调推 UI。
- UI 线程不做长任务：Ticker 线程按 `busy` 决定 16ms / 40ms 唤醒，播放中只脏底栏。

### 7.2 绘制管线

```
paint_all
  fill_rect_gdi(页面色)
  ├─ draw_titlebar
  ├─ draw_sidebar
  ├─ draw_main            （view / mode 分派：settings | playlists | grid | track_list | search）
  ├─ draw_bar_chrome      （底栏直接每帧画，不再有 Chrome 位图缓存）
  ├─ draw_bar_live        （进度、时间、音量）
  ├─ draw_menu            （排序下拉）
  ├─ queue::draw          （队列弹窗）
  └─ ctx::draw            （行右键菜单，最顶层）
```

`paint_panels` 按四个面板（标题条/侧栏/主区/底栏）与脏矩形求交，只重画相交面板；弹层（`menu` / `queue` / `ctx`）在增量路径里也要补画。

**两条硬规则（踩过坑）**：
1. **面板矩形不得重叠**。`title_panel` 是 `0..TITLE_H`，`side_panel` / `main_panel` 必须从 `side_y` / `main_y` 起，不能 `-6`。
2. **面板重绘必须裁到自身矩形**（`render::clip_panel`）：GDI 侧 `clip_push`，GDI+ 侧 `GdipSaveGraphics + GdipSetClipRect`。`elevate` 的阴影画在卡片外 6px，不裁会越过边界、逐帧叠在邻居的旧像素上。

### 7.3 数据模型

- `State.tracks` 是唯一真源。派生缓存与重建入口：

  | 缓存 | 内容 | 谁负责重建 |
  |---|---|---|
  | `order` | 当前视图的 track 下标 | `refresh_order` |
  | `rows` / `row_y` / `rows_h` | 列表行表（含歌手分组标题行） | `rebuild_rows`（被 `refresh_order` 调） |
  | `album_order` / `albums` | 专辑总览与聚合 | `rebuild_albums` + `rebuild_album_order` |
  | `artists` | 歌手总览 `(显示名, 曲目数)` | `rebuild_artists` |
  | `folders` | 侧栏文件夹分组 | `rebuild_folders` |
  | `az` | A-Z 可用字母位图 | `rebuild_az` |
  | `search_hits` | 搜索命中下标 | `rebuild_search` |

  **任何影响筛选 / 排序 / 搜索 / 曲库的操作都要调 `refresh_order()`**（它会串起上面大半张表）。只改排序或只改搜索词的路径，也要走对应 rebuild，不要就地改 `order`。

- **播放队列 = 用户"从某个列表开始播放"时的快照**。只有四种情况会改写：① 点「播放全部」；② 双击队列外的歌（`play_at` 发现 `!queue.contains(idx)`）；③ 队列弹窗里拖拽重排；④ 切到随机模式（`rebuild_shuffle` 洗**当前队列**，不是洗当前列表）。切视图 / 换排序 / 改搜索 / 退出随机都**不动**队列。
- `PlayMode`：三态 `Loop`（默认，回环）/ `Single` / `Shuffle`；旧配置值 `"sequential"` 读入归 `Loop`。
- **排序与 A-Z 栏同尺**：`sort_bucket` 返回 `(首字母桶, 小写全文)`；中文首字母走 `pinyin::initial_of`（GB2312 区段 + `WideCharToMultiByte`），非汉字落 `#`。
- **列表行高不统一**：歌手分组排序下，`rebuild_rows` 会插 34px 的 `Row::Header`，歌曲行 54px。**一切**滚动上限、命中、定位、A-Z 跳转都必须走 `rows` / `row_y` / `rows_h` / `row_at` / `row_of_track`。
- **自建歌单**：`cfg.playlists: Vec<Playlist{ name, tracks: Vec<String> }>`，曲目存**绝对路径**（同 `liked`，抗重扫）。三视图：`Playlists`（总览，行由 `cfg.playlists` 驱动、无 `order`）/ `Playlist(pi)`（详情，path→下标解析、不排序、不插分组头、无 A-Z）/ `PlaylistAdd(pi)`（添加页，`order` = 整个曲库，整行点一下即加入或移出）。行尾图标走 `ui/list.rs::RowIcon`（`Heart`/`Remove`/`Add`/`Check`），命中复用 `Hit::heart`，语义按视图解释。改名复用搜索框的真 `EDIT`（`RENAME_ACTIVE` / `RENAME_TEXT` / `RENAME_DONE` + `State::renaming`）。
- **歌手**：`artists` 由 `norm_artist` 归并（「王力宏&章子怡」「A feat. B」都归主唱），空歌手显示「未知歌手」。`Artist(pi)` 详情页的 `order` 由歌手名过滤得到，不排序、不插分组头、无 A-Z。

### 7.4 音频时钟（唯一口径）

- `Shared::elapsed` 是**已播放的交错采样数**（`总样本 = 帧数 × 声道数`），`elapsed_ms() = elapsed * 1000 / (out_rate * out_ch)`。**不要再出现 `/88_200` 或 `/44_100` 这种把采样率写死的换算**。
- `Shared::total_out` 是解码侧已产出的交错采样数（含 seek 后的偏移），`finished()` = `playing && ended && total_out > 0 && elapsed >= total_out`。用采样数判断放完，比用元数据时长可靠（mp3 无 Xing 头时时长是估算的）。
- seek：UI 写 `seek_req`（毫秒，`NO_SEEK = u64::MAX` 表示无请求），解码线程 `swap` 后在 symphonia 里 `seek(SeekMode::Accurate, SeekTo::Time)`，然后 `decoder.reset()` + `conv.reset()` + 清 ring + 重置 `elapsed`/`total_out`。
- 输出采样率/声道来自 `default_output_config()`，不是硬编码；`out_rate` / `out_ch` 就是换算基准。

---

## 8. 关键机制与踩坑史（"代码没错但没效果"先查这里）

1. **GDI vs GDI+ 颜色**：GDI 画笔/画刷要 `COLORREF`（`c_*`，alpha 恒 0）；GDI+ 要 ARGB（`g_*` / `ga()`）。把 `c_faint()` 传给 `GdipCreatePen1` 会画出透明笔。
2. **GDI+ 与 GDI 混用同一个 DC 时，画 GDI 文字前必须 `GdipFlush`**：GDI+ 是批处理的，排队的填充可能晚于 `TextOutW` 执行，把文字整块盖掉。`fill_round` / `fill_triangle` / `elevate` 末尾都已 flush；新写的 GDI+ 填充原语也要跟。
3. **裁剪不可嵌套覆盖**：`draw_cover` 内部 `GdipSetClipPath` 后若 `GdipResetClip`，会把**调用方**的视口裁剪一起清掉（宫格画到标题栏、行压住表头）。必须 `GdipSaveGraphics` / `GdipRestoreGraphics`。
4. **文字不吃 GDI+ 裁剪**：`TextOutW` 只认 DC 区域，滚动容器必须 `clip_push` / `clip_pop`。
5. **文字垂直居中只能用 `DT_VCENTER`**：`gfx::text_center_y` 走 `DrawTextW(DT_VCENTER|DT_SINGLELINE|DT_NOPREFIX)`。历史实现用 `cy + 0.36·size` 猜基线，12px 偏 1~2px、22px 偏 3px，全项目文字一起偏；不要退回"估算基线"。
6. **Z 序**：搜索框是真 `EDIT` 子窗口，必须 `SetWindowPos(HWND_TOP)`；frame `WS_CLIPCHILDREN`，canvas `WS_CLIPSIBLINGS`。自绘弹层的 Z 序见 §2.4-3。
7. **hover 清理**：nwg 无 `OnMouseLeave`，靠 `TrackMouseEvent(TME_LEAVE)` + 原子标志 `HOVER_LEAVE`，由 paint 消费（直接改 state 会和 `borrow_mut` 撞车）。新增悬停字段必须加进清理列表。
8. **脏矩形漏侧栏**：`side_panel.right == main_panel.left`，相交判断认为不相交，必须显式 `redraw_side`。
9. **双击自己计时**：窗口类无 `CS_DBLCLKS`，用 `GetDoubleClickTime()` + `now_ms()`。
10. **改 `row_h` / `card_h` / `head_h`** 会连带改滚动上限与命中区：绘制、`grid_content_h`、`hit_rows` 三处都要看（有歌手分组时还要看 `rows`）。
11. **缓存 key 漏项**：`ImmBg` / 封面等缓存少一个状态就会"点了不重绘"。
12. **`static mut` 别取引用**：`Option<String>.take()` 会触发 `static_mut_refs`，一律用 `Mutex<Option<_>>`。
13. **空串崩溃（2026-11-29）**：见 §2.4-4。`0xC000041D` + 事件日志里"错误模块 USER32.dll"就是这个；排查剧本见 §14.1。
14. **缓存句柄的所有权**：`gfx::solid_fill` / `gdi_brush` / `font_for` 返回的句柄归缓存所有，调用方 Delete 会造成"下一帧用已释放句柄"的随机崩溃。只有本函数内新建的 pen / path 才由本函数删。
15. **量测/省略缓存会随曲库膨胀**：`MEASURE` 到 8192 条整体清空、`ELLIPSIS` 到 2048 条整体清空；改动键结构时两个阈值要一起看（键里必须含字号、字重、最大宽度）。

---

## 9. 代码地图（按"想改什么"索引）

| 想改 | 去哪 |
|---|---|
| 窗口 / 消息循环 / 搜索框子控件 / 右键消息 | `main.rs`：`frame_proc`、`canvas_proc`（含 `WM_RBUTTONDOWN`）、`edit_proc`、`make_frameless` |
| 事件总调度（点击、滚轮、键盘、改名收尾） | `main.rs` 的 `full_bind_event_handler` 闭包（按钮 id 见 §9 末） |
| 尺寸与锚点（行高、卡片、表头、底栏、歌单/歌手行表） | `layout.rs`：常量区 + `Layout` 方法（`pl_row*`、`pl_*_btn`、`ctx_rect`） |
| 命中测试顺序 | `ui/mod.rs::hit_test`（**顺序即行为契约**，见 §2.4-3） |
| 列表容器 / 表头 / 吸顶分组头 / 定位键 | `ui/library.rs`：`draw_table`、`draw_table_header`、`draw_locate` |
| 歌曲行本身（序号 / 标题 / 歌手 / 专辑 / 时长 / 行尾图标） | `ui/list.rs`：`track_row`、`TrackRow`、`RowIcon`、`row_backdrop` |
| 滚动条 / 视口裁剪 | `ui/scroll.rs`：`bar`、`main_clip` |
| 宫格布局 | `ui/library.rs::draw_grid`、`card_pos` / `grid_*`（layout） |
| 宫格卡片 | `ui/cards.rs::card` |
| 专辑页 / 专辑列表 | `ui/library.rs::draw_track_list` 的 `View::Album` 分支、`draw_album_list` |
| 歌单三页（总览 / 详情 / 添加） | `ui/content.rs`：`draw_playlists`、`pl_head`、`pl_pill`；逻辑在 `state.rs::new_playlist` / `delete_playlist` / `rename_playlist` / `toggle_playlist` / `remove_from_playlist` |
| 歌手两页（总览 / 详情） | `ui/content.rs`：`draw_artists`、`draw_track_list` 的 `View::Artist` 分支；数据在 `state.rs::rebuild_artists` |
| 搜索页 | `ui/content.rs::draw_search` |
| 设置页 | `ui/content.rs::draw_settings` + `layout.rs::settings_*` |
| A-Z 索引 | `ui/content.rs`：`AZ_LETTERS`、`draw_az_rail`、`az_jump`；可用位图由 `state.rs::rebuild_az` 算 |
| 库头 / 播放全部键 / 排序胶囊 / 视图切换 | `ui/content.rs::draw_library_header`、`draw_play_all` |
| 侧栏（纯文字导航 + 文件夹 + 统计） | `ui/sidebar.rs::draw_sidebar` |
| 底栏（进度 / 时间 / 音量 / 传输键 / 模式） | `ui/player_bar.rs`：`draw_bar_chrome`、`draw_bar_live`、`hit_transport` |
| 播放队列弹窗（含拖拽重排） | `ui/queue.rs::draw` / `hit`；重排在 `state.rs::move_queue` |
| 行右键菜单 | `ui/ctx.rs`（`ITEMS` + `draw` + `hit` + `copy_text`）；动作在 `main.rs` 的 `btn 50..55` |
| 沉浸页 / 歌词 | `ui/immersive.rs`（绘制 + `hit`）；歌词推进在 `state.rs::step_anim` |
| 字体 / 文本 / 省略 / 画刷缓存 | `render/gfx.rs`：`font_for`、`text`、`text_center_y`、`text_w`、`text_w_cached`、`ellipsize`、`solid_fill`、`gdi_brush` |
| 字形（14 个） | `render/gfx.rs`：`glyph_*`（行尾的叉/加号/对勾在 `ui/list.rs`，不在字形集里） |
| 整帧合成 / 脏矩形 / 面板裁剪 | `render/mod.rs`：`paint_all`、`paint_panels`、`clip_panel` |
| 阴影 | `render/elevate.rs` |
| 封面解码 / 缩略图缓存 | `render/cover.rs` |
| 状态 / 排序 / 队列 / 搜索 / 派生表 | `state.rs`：`refresh_order`、`rebuild_rows`、`rebuild_album_order`、`rebuild_artists`、`rebuild_folders`、`rebuild_az`、`rebuild_search`、`rebuild_shuffle`、`play_all`、`insert_next`、`move_queue` |
| 扫描 / 播放控制 / 加文件夹 | `app.rs`：`collect_audio`、`add_paths`、`play_at`、`step_track`、`want_set` |
| 配置读写 | `config.rs`（手写 JSON，原子写入；含 `playlists`） |
| 配色 / 透明度 | `theme.rs`：`DARK_T`、`LIGHT_T`、`th()`、`c_*`、`g_*`、`hov` |
| 音频（时钟 / seek / 重采样） | `audio.rs`：`Shared`、`Ring`、`Conv`、`decoder_thread`、`start_audio` |
| 内存峰值 / 工作集 | `mem.rs` |

**按钮 id（`Hit.btn`）现行分配**：1 播放/暂停、2 上一首、3 下一首、4 专辑页播放全部、5 队列弹窗、6 视图切换、7 排序、8 主题、9/14/37 沉浸、10..12 窗口键、13 标题拖拽、20 加文件夹、22 重扫、26 搜索框、27 播放全部（库头）、28 文件夹折叠、29 定位、30 专辑返回、33/34 关队列、35（已废）、36 播放模式、37 沉浸（底栏）、38 沉浸页进度、39 沉浸页歌词行、40..46 歌单页动作（40 新建/41 播放全部/42 加歌/43 改名/44 删单/45 完成/46 返回）、50..53 右键菜单项、54 菜单内空白、55 菜单外。
**导航 id**：1 全部歌曲、2 歌手、3 专辑、4 我喜欢、5 最近播放、6 歌单、7 队列、8 设置。

---

## 10. 状态与路线图

### 10.1 当前状态（2026-11-29）

| 能力 | 状态 | 说明 |
|---|---|---|
| 播放 | ✅ 已实机 | 多格式、自适应采样率/声道、自动续播、进度拖拽、模式三态 |
| 队列 | ✅ 已实机（用户复现后修复） | 快照语义；拖拽重排 |
| 曲库 | ✅ 已实机 | 多文件夹扫描、专辑聚合、歌手列表、A-Z、搜索 |
| 歌单 | 待实机 | 增删改查全部落盘，`cargo check` 0/0 |
| 右键菜单 | 待实机 | 播放 / 下一首播放 / 收藏 / 复制标题 |
| 歌手页 | 待实机（崩溃已修） | 2026-11-29 修复空串闪退，需复验 |
| 内存 | 部分达成 | 稳态 ~7–9MB；**峰值 ~16MB 未达标**（见 §10.3） |

> 判定口径：「已实机」= 维护者跑过 `cargo run --release` 并反馈可用；「待实机」= 只过了 `cargo check`。**不要**把「待实机」写成「已完成」。

### 10.2 待办（按优先级，每项都能独立验收）

| # | 事项 | 验收标准 | 备注 |
|---|---|---|---|
| 1 | **拆 `ui/content.rs`**（✅ 2026-11-29） | 已拆出 `search` / `settings` / `playlists` / `artists` / `library` 五个文件，`content.rs` 1436 → **597 行**；对外 API 用 `pub(crate) use` 保持不变 | 拆分完成，后续新增页面直接另起文件 |
| 2 | **列表多选批量**（✅ 2026-11-29） | Ctrl 切换 / Shift 连选 / Ctrl+A 全选 / Esc 退出；浮动条：下一首播放 / 加入队列 / 收藏 / 取消 | 已做，见 `ui/selbar.rs` + `State::sel`。宫格 / 队列弹窗 / 设置 / 三个总览页不显示；「加入歌单」需歌单选择浮层，暂未做 |
| 3 | **队列页与弹窗视觉统一**（✅ 2026-11-29） | 行底色同走 `row_backdrop`；两处都有行尾 × 移除与清空 | 已做，见 TODO P1-3 |
| 4 | 快捷键全集 | Enter 播放选中、Del 移出歌单、Ctrl+O 加文件夹、M 静音；README 出快捷键表 | TODO P1-1 的延伸 |
| 5 | 轻量统计页 | 最近播放 + 播放次数 Top 20，持久化到 `config.json` | TODO P1-6，+0.05MB |
| 6 | 迷你窗（置顶） | 小窗播放控制 + 曲目信息 + 进度；不含歌词 | TODO P2-4，+0.2MB |
| 7 | 托盘 + 全局媒体键 | 关窗最小化到托盘仍能播；VK_MEDIA_* 生效 | TODO P2-3，+0.02MB |
| 8 | DPI 缩放 | 150% 缩放下不错位；`layout.rs` 引入缩放系数 | 现在全是 1x 常量，工作量集中在 layout |
| 9 | 峰值内存 < 10MB | 退出时 `[mem] peak working set` < 10240KB | TODO P0，**未排期**：要改解码路径，单独一轮 |
| 10 | 结构清理（低优先） | `Layout` 后缀统一、按钮 id 改 `enum Btn`、字号常量 `FS_*` | 每项单独一轮，不夹带行为改动 |

### 10.3 技术债（已知，未处理）

| 项 | 说明 |
|---|---|
| 峰值内存（已修，待实测） | 根因是 `decode_cover` 的 `vec![0u8; len]`（≤6MB）整块读入，不是解码本身；已改 64KB 定长缓冲流式搬运，WIC 缩放只占 100KB |
| 歌单能力有限 | 无封面、无 m3u 导入导出、不能批量加歌（多选做完后可解） |
| 歌单下标即身份 | `View::Playlist(pi)` 用 `Vec` 下标，删除靠 `delete_playlist` 修正；没有稳定 id |
| 封面固定 160px | 高分屏 2x 需要重算 |
| 扫描缓存指纹精度 | `scan_cache` 用「文件大小 + mtime(秒)」判定未改动；同一秒内替换且大小相同的文件会被误判为未变（极罕见）。要更强可加首 64KB 哈希，但会重新引入读盘成本 |
| 少数格式无解码器 | APE / WMA / Opus（symphonia 无 ape/wma，opus 未开 feature）；mp3 无 Xing 头时时长是估算，VBR 会偏 |
| GDI+ 描边笔未复用 | 剩 16 处 `GdipCreatePen1` 每次新建；实心画刷与文字量测已缓存，等有性能证据再做 |
| 无 DPI 缩放 | 已声明 Per-Monitor V2，但布局都是 1x 像素 |
| 大文件 | `main.rs` ~1850 / `content.rs` ~1170 / `state.rs` ~1520（`content.rs` 已拆出 `settings`/`search`，余 library/playlists/artists） |

### 10.4 已完成归档（按时间倒序，一行一批）

| 日期 | 批次 | 结果 |
|---|---|---|
| 12-01 | 界面观感批次（侧栏选中/播放全部胶囊/占位封面/SQ 中性化/表头线/空态插画） | 已过 check，待实机 |
| 12-01 | 底栏重做 + 抗锯齿：`GdipSetSmoothingMode 2→4`（原来的 2 是 HighQuality，不抗锯齿，图标才有毛边）；底栏高 **64→72**、控制行 y=+27、进度线通栏（左右各让 64 给时间标签，`bar_time_y()`）、左侧封面 48/圆角 10 + 曲名 14/600 + 歌手 12/400、播放钮 46、上/下一首 19、模式键 34 底盘、右侧「沉浸 / 队列 / 更多」三键等距 48（**修掉原来 immersive 与 more 位置重叠**）、音量 4px 细轨 + 常显圆点；行内音质标签 26×14→28×15、与标题间距 8→10 | 已过 check，截图验证 |
| 12-01 | 对标铃音 S1–S3：`ROW_H 48→60`、`idx_w 38→48`、行封面 30→40（圆角 8）、行标题 13→15/600、副列 11→12/500、行底 1px `hov(7)`；`TITLE_H 52→56`（窗口键 y 7→13、搜索胶囊 y 9→15）；搜索胶囊聚焦/悬停外圈 2px 淡 accent；**底栏空闲 2s 自动滑出**（`State::bar_anim` + `Layout::slid()` 绘制命中同源 + `BAR_TIMER` 一次性定时器，指针回到底栏立刻滑回） | 已过 check，截图验证 |
| 11-29 | 批 1：封面流式搬运（峰值）、缩略图键加文件大小、缓存按 50MB 字节上限、`install_panic_hook` → `crash.log` | 已过 check，峰值待实测 |
| 12-01 | UI 重构（批 A/B/C + 底栏/歌词）：新增 `theme::scale` 设计标尺（圆角 4 档 / 间距 6 档 / 字号 6 档 / 字重 4 档）；`TITLE_H 44→48`、`ROW_H 54→52`、`CTX_ITEM_H 40→36`、`LYR_SLOT 46→52`；侧栏行高与字重（13/500，选中 600）；搜索胶囊改全圆；列表当前曲改三竖条指示、时长去掉 accent；表头 11/500；卡片光晕降到六成 | 已过 check，待实机 |
| 12-01 | ReplayGain：`Track.gain` 读 Vorbis Comment / 原始标签键；`scan.bin` 升 SCN2；`Shared.rg` 在回调里相乘，上限 1.0 只衰减；设置页「播放」分组开关 | 已过 check，待实机 |
| 12-01 | 队列持久化：`Config` 加 `queue` / `queue_pos` / `queue_ms`；`persist_queue`（退出与隐藏时写路径）、`restore_queue`（曲库就绪后映射回下标，不自动播）、`resume_ms` + `shown_elapsed_ms` 显示上次位置、`app::toggle_play` 统一四个播放入口 | 已过 check，待实机 |
| 11-29 | 扫描指纹缓存：新增 `scan_cache.rs`（`scan.bin`，二进制紧凑格式），`add_paths` 命中指纹跳过解析；首次运行回填全库，第二次启动全命中 | 已过 check，待实测 |
| 11-29 | 标题栏收敛 + 最小化到托盘 + 关闭确认框：`ui/confirm.rs` 自绘模态（遮罩+卡片+两按钮+记住勾选），`Config.close_action` 0/1/2；最小化走 `tray::WM_HIDE_TRAY`；标题栏删掉隐藏键，只剩主题+窗口三键 | 已过 check，待实机 |
| 11-29 | 托盘入口 + 沉浸页按钮重排：标题栏新增「隐藏到托盘」键（id 15，走 WM_CLOSE 复用隐藏）；沉浸页隐藏标题栏三个键，改为左上返回（47）+ 右下收起（9）；`search_box` 右缘 216→252 | 已过 check，待实机 |
| 11-29 | 托盘 + 媒体键：`tray.rs`（`NIM_ADD` 托盘、右键菜单、`WM_APPCOMMAND` 处理三个媒体键（不注册热键、不影响其它播放器））；窗口过程 → `PENDING` + nwg `Notice` → 主循环执行；关闭 = 隐藏到托盘（首次气泡），隐藏时释放 UI 缓冲、`OnPaint` 直接返回 | 已过 check，待实测 |
| 11-29 | 空串闪退修复：`gfx::text` / `text_center_y` / `text_w` 对空串早退；空歌手显示「未知歌手」 | 已过 check，待实机 |
| 11-29 | 歌手页改成真的歌手列表：`State::artists` + `View::Artists` 列表 + `View::Artist(pi)` 详情 | 已过 check，待实机 |
| 11-28 | 行右键菜单 + 下一首播放：`ui/ctx.rs`、`State::insert_next`、`WM_RBUTTONDOWN` | 已过 check，待实机 |
| 11-28 | 队列语义 + 多格式：队列=快照（删 `queue_key`/`context_key`/`shuffle_matches`）；symphonia 扩到 7 种格式 + ID3/MP4 封面 + `total_out` 判停 | 已实机（用户复现后修复） |
| 11-28 | 自建歌单：`cfg.playlists` + 三个视图 + 行尾 `RowIcon` + 复用 EDIT 改名 | 已过 check，待实机 |
| 11-28 | 队列拖拽重排：`queue_drag`/`queue_drop` + `move_queue` + 落点线 | 已过 check，待实机 |
| 11-28 | 组件化一二三：新增 `ui/list.rs`、`ui/scroll.rs`、`ui/cards.rs`，三处重复绘制收敛 | 已过 check，待实机 |
| 11-28 | 帧内缓存四件套：`folders` / 画刷缓存 / 文字量测缓存 / `search_hits` | 已过 check，待实机 |
| 11-28 | 层级归位与构建：`LYR_SLOT` 进 layout、歌词 lerp 进 `step_anim`、`[profile.release]` | 已过 check，待实机 |
| 11-28 | 体检修复批次：`audio.rs` 重写（`elapsed`/`seek_req`/`default_output_config`/三次插值）、自动续播、进度拖拽、沉浸页命中、`ensure_visible`、设置页滚动、ID3v2 跳过、A-Z 预计算 | 已过 check；其中播放/进度已随 11-28 实机 |
| 11-28 | P0 峰值收口：WIC `IWICBitmapScaler` 流式解码 + 磁盘缩略图缓存 + 1500 张上限清理 | 已过 check，峰值仍 ~16MB |
| 11-28 | 封面/A-Z/歌手分组：两级瓦片、A-Z 槽位自适应、歌手排序插吸顶头 | 部分被后续「单级 160px」取代 |
| 11-28 | 列表封面 + 滚动性能、列表去封面、封面单级 160px | 三批互相推翻，最终形态：**列表无封面、宫格单级 160px** |
| 11-28 | 内存两轮压缩：热/温封面区、删 `Chrome` 位图缓存、最小化紧凑模式 | 稳态 ~7–9MB |
| 11-28 | 对齐与重绘修复：面板裁切、`text_center_y` 改 `DT_VCENTER`、侧栏选中态、层级 `GdipFlush`、`clip_begin/end` | 已过 check，待实机 |
| 11-28 | 库头/侧栏/交互收敛：播放全部独立、侧栏纯文字、排序与 A-Z 同尺（拼音桶） | 已过 check，待实机 |
| 11-28 | 底栏重设计与代码库整理：模式三态、双弧图标、import 收敛、死代码清理 | 已过 check，待实机 |
| 11-27 | P0 九条 + 第二轮反馈：表头被压、宫格越界、浅色发虚、中文 A-Z、阴影升级 `elevate.rs` | 已过 check，待实机 |

---

## 11. 验收清单（每轮交付前手工走一遍受影响的项）

1. 深色 / 浅色各看一次：标题条、侧栏、表头、列表、宫格、设置页、沉浸页。
2. 列表滚到顶/底、宫格滚到顶/底：无越界绘制、末行标题完整、表头不被压。
3. 本地音乐切宫格 = 歌曲卡；专辑入口切宫格 = 专辑卡。
4. 搜索 300ms 出结果、Esc 清空、结果内双击播放与"播放全部"正常。
5. 红心 → 我喜欢页出现；取消 → 消失；重启仍在。
6. A-Z 点 K → 《开不了口》在列；`#` 兜底正常。
7. 底栏：播放/暂停、上一首/下一首、模式三态循环（图标与 accent 同步）、音量拖拽、队列按钮高亮、沉浸页进出。
7b. 库头：只有「播放全部」一个图标键，与视图切换、排序胶囊同一条基线；模式切换只在底栏。
7c. 侧栏：纯文字、垂直居中、无图标；计数右对齐；第 6 项是「歌单」。
7d. A-Z：点 K 能定位到拼音 K 开头的歌，且上下相邻行同属 K 组。
8. 进度条：0 进度有滑块、时间与两端对齐、不溢出色块；拖动松手才跳转。
9. 滚动、hover、按下、弹层开合均无残留高亮。
10. 关窗再开：窗口位置/大小、主题、视图模式、音量、播放模式、文件夹折叠、歌单全部还原。
11. **歌手页**：列表显示「N 首」；空歌手显示「未知歌手」；点行进详情，返回键 / Esc 回总览；详情页播放全部可用。
12. **歌单**：新建 → 加歌（整行点选）→ 改名（Enter/Esc/失焦三种）→ 移出单曲 → 删歌单；重启后仍在。
13. **右键菜单**：任意歌曲行右键出四项；点菜单外 / Esc 收起；点菜单时不会误触音量条或进度条。
14. **队列语义**：搜索某歌手 → 播放全部 → 切到全部歌曲 → 看队列，仍是搜索那批；播完自动接的是队列里的下一首。
15. **多格式**：mp3 / m4a / wav / ogg 都能进库并播放；48k / 单声道文件不变速不变调。
16. **队列拖拽**：按住行拖动有淡底与落点线；松手顺序生效；原地松手只是选中。

---

## 12. 历史决策（不要推翻，除非维护者明确要求）

| 决策 | 原因 |
|---|---|
| 不用 egui / iced / tauri，全 GDI+ 自绘 | 视觉完全可控 |
| 搜索框用真 `EDIT` 子窗口 | 自绘收键盘在实机不可靠（IME、选区、剪贴板）；歌单改名也复用同一个 EDIT |
| 配置手写 JSON，不引 serde | 结构简单，不为它增加依赖与编译时间 |
| 曲库不建数据库 | 启动全量扫描 <1s，避免索引不同步 |
| `liked` 与 `playlists` 存绝对路径 | 重扫后下标会错位 |
| 播放队列 = 快照，切视图不改写 | 用户播放的是"那批歌"；旧实现切视图就重建队列，导致 32 首变 241 首 |
| 洗牌只洗队列，不洗当前列表 | 洗的是"待播"，不是"屏幕" |
| 播放模式只有三态（无"顺序播放"） | 与"列表循环"唯一差别是尾部停止，实际无此需求 |
| 歌单做成三个视图（总览 / 详情 / 添加） | 侧栏塞歌单会溢出（固定偏移无滚动）；添加页整行点选比拖拽可靠 |
| 歌手页是"一行一位歌手 + 详情页" | 原实现只是把全部歌曲换个标题，等于没有歌手页 |
| 右键菜单只做四项（不含"在文件夹中显示"） | 后者要再取 shell32 API；现阶段收益低 |
| 空串在文本原语层早退，不在调用处判空 | 一处兜住全部元数据（artist/album/title 都可能为空） |
| `decode_cover` 放 `render/cover.rs` | 用了 WIC/ole32，放进零 UI 的 `flac.rs` 会破坏红线 |
| 阴影唯一出口 `render/elevate.rs` | 多层实心矩形会产生硬边台阶 |
| `shuffle_*` / `first_letter` / `norm_artist` 放 `state.rs` | 放 `app.rs` 会形成 `state ↔ app` 循环依赖 |
| 实心画刷按颜色缓存、句柄不许 Delete | 每帧几百次 Create/Delete，是稳定态最大热点；所有权归缓存才不会随机崩 |
| 默认先给方案再写代码 | 维护者要先做取舍；只有明确说"直接改 / 都可以"才进代码 |

---

## 13. 与 Agent 协作的交付格式

- 中文，**结论先行**，能表格不段落；不解释"什么是 `Box`"这类基础概念。
- **默认先出方案，不动代码**（§1-7）。方案按五段输出：① 现象/根因 ② 建议清单（采纳 / 取舍 / 舍弃，逐条给理由）③ 分步实施（每步可独立验收）④ 验收方法 ⑤ 风险与待确认项。维护者说"直接改 / 立即修改 / 都可以"时才进入修改。
- 交付 = 表格「文件 → 改了什么 → 为什么」+ 一条**实际执行的命令与其退出码**+ 需人工回归的点（H3 / H4）。
- 验证结论只分三档：**已实机** / **已过 check** / **未验证**。没跑过的不许写"应该没问题"。
- 不确定就说不确定，并给出验证方法；**不编造行号或函数名**。
- 被驳回先接受，不辩解；维护者判断优先。
- 收尾自检：我是不是又跑了不该跑的构建 / 改了版本号 / 动了无关代码 / 该更新的文档没更新 / 把"待实机"写成了"完成"。

---

## 14. 排查手册（症状 → 三步定位）

> 通用前提：这个程序是 **Windows 子系统**，没有控制台，`println!` 和 panic 都看不到。要么写文件，要么用下面的开关法。

### 14.1 闪退（进程没了 / `0xC000041D` / `0xC0000005`）

1. **看事件日志**：`Get-WinEvent -LogName Application -ProviderName 'Application Error'` 找 `错误模块名称` 与 `异常代码`。
   - `USER32.dll` + `0xC000041D` → 几乎一定是**窗口回调里画字时传了空串**（§2.4-4）或回调里发生了 panic。先按 §14.1-3 定位到函数。
2. **确认是 panic 还是原生崩溃**：在 `main()` 开头临时挂 `std::panic::set_hook` 写文件；文件为空 = 原生 AV（走 3），有内容 = Rust panic（直接看位置）。
3. **二分绘制**：给可疑函数加 `RP_NO_ROWS` 之类的 env 开关，逐段提前 `return`；再用 `OpenOptions::append` 把每轮循环的 `i` 与关键数据写进工作目录的日志，跑一次看最后一行停在哪。
4. **复现脚本**：`Start-Process .\target\debug\RustPlayer.exe -PassThru -RedirectStandardOutput o.log -RedirectStandardError e.log` → `Sleep` → `GetWindowRect` + `SetCursorPos` 模拟悬停 → 看 `$p.HasExited`。
   - 坑：**每个 pwsh 调用都是新进程**，`Add-Type` 每次都要重新声明；崩溃后 WER 对话框会让进程短暂存活，`HasExited` 短时间内可能仍是 False，要看更长或看日志。
5. 收尾：删掉 panic hook、env 开关、日志文件（`grep RP_` 确认无残留）。

### 14.2 白屏 / 整块不画

- 先看是不是 `GdipFlush` 没跟上（§8-2）：填充把文字盖了。
- 再看裁剪是否被 `GdipResetClip` 清掉（§8-3），或 `clip_push` 没配对。
- 最后看 `paint_panels` 的面板矩形是否重叠（§7.2 硬规则 1）。

### 14.3 点了没反应

- 打印 `hit_test` 的返回值（临时 `writeln!` 到文件）：是不是被上层分支提前 `return` 了（菜单 / 队列弹窗 / 沉浸页）。
- 检查按钮 id 是否撞号（§9 末的分配表）。
- 检查命中用的矩形与绘制用的是不是同一个 `Layout` 方法。

### 14.4 滚动了但内容不刷新 / 残留高亮

- 检查 `HOVER_LEAVE` 清理列表是否漏了这个新字段（§8-7）。
- 检查缓存 key 是否漏了外观状态（§8-11）。
- 检查增量重绘是否漏画弹层（`menu` / `queue` / `ctx`）。

### 14.5 文字位置偏 / 字被裁

- 一律用 `text_center_y`（`DT_VCENTER`），不要自己算基线（§8-5）。
- 文字不吃 GDI+ 裁剪，滚动容器要 `clip_push/pop`（§8-4）。
- 宽度先用 `text_w_cached` 量，再 `ellipsize`；不要在绘制里重复二分。
