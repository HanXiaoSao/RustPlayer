# RustPlayer 开发规范

> 本仓库唯一的开发规范文档。`README.md` 只面向使用者，`TODO.md` 只做任务跟踪；三者冲突以本文为准。
> 版本 `0.1.0`（未发布）。Windows 本地音乐播放器：FLAC / MP3 / M4A（AAC + ALAC）/ AAC / WAV / OGG Vorbis，Rust + Win32 + GDI+ 全自绘，无第三方 UI 框架。

**技术立场**：保持 Windows 原生自绘；架构按责任边界分层，不按目录数量分层；内存不设硬上限，但每一 MB 必须有归属、上限与失效规则。

---

## 目录

| 节 | 内容 | 什么时候读 |
|---|---|---|
| §0 | 项目现状与入手顺序 | 新会话第一件事 |
| §1 | 铁律 + 任务卡硬需求 | 每次动手前 |
| §2 | 开发规范（分层 / 命名 / 样式 / 四条军规 / 资源 / **内存与性能** / checklist） | 写任何代码前 |
| §3 | 目录与文件组织 | 新建文件 / 拆模块前 |
| §4 | 构建与验证 | 每次交付前 |
| §5 | 提交流程与代码审查 | 提交 / 合并前 |
| §6 | 文档维护责任 | 改完功能后 |
| §7 | 架构要点（线程 / 绘制 / 数据 / **音频实时安全** / **扫描** / 持久化） | 不熟悉某块时 |
| §8 | 关键机制与已知陷阱 | 遇到"代码没错但没效果"时 |
| §9 | 代码地图（想改 X 去哪） | 定位文件时 |
| §10 | 现状 / 路线 / 技术债 / 明确不采纳 | 不知道做什么时 |
| §11 | 验收清单 | 交付前 |
| §12 | 历史决策 | 想改设计时 |
| §13 | 与 Agent 协作的交付格式 | 交付时 |
| §14 | 排查手册 | 出 bug 时 |

---

## 0. 项目现状

**是什么**：单人维护的 Windows 本地音乐播放器。界面全部 GDI/GDI+ 自绘（不用 egui / tao / tauri），搜索框是原生 `EDIT` 子窗口，配置是手写 JSON，曲库采用"启动读缓存 + 后台校准"。

**能力边界**：

- 播放：多格式解码、按声卡自适应采样率/声道、播完自动续播、进度拖拽 seek、歌词与进度同源。
- 曲库：多文件夹递归扫描、专辑聚合、歌手总览与详情、A-Z（中文按拼音）、搜索、播放队列（快照语义 + 重启恢复 + 拖拽重排）、自建歌单三页。
- 扫描：后台线程执行，有原子进度与取消；重扫同步新增 / 修改 / 删除。
- 界面：深浅两套主题、列表/宫格、沉浸页、右键菜单、悬浮底栏、多选批量条、迷你窗、关闭确认、系统托盘 + 媒体键。

**尚未达标**（详见 §10.2、§10.3）：`State` 反向依赖 render / Win32、无 DPI 缩放、无 Opus/APE/WMA。

**质量现状**：`cargo check` 0 error 0 warning，`cargo test` 全绿；多数功能只过了编译与单测，未做完整实机验收（判定口径见 §10.1）。

**入手顺序**：§1 铁律 → §2 规范（尤其 §2.4、§2.8）→ §9 地图 → §10 路线。
**当前禁区**：不动 `.workbuddy/`、`target/`、`test_flac100/`（2.6G 测试音频）；不改版本号；不新增依赖（除非维护者点头）。

---

## 1. 铁律（违反一次即驳回）

| # | 规则 | 说明 |
|---|---|---|
| 1 | **构建与运行分工** | Agent 可自跑 `cargo check` / `cargo build` / `cargo test`；**`cargo run --release` 的实机验收由维护者做**。每次执行回传真实输出尾部与退出码 |
| 2 | **不改版本号** | `Cargo.toml` / `Cargo.lock` 的 `version`、任何 tag，只有明确要求才能动 |
| 3 | **纯模块零 UI、零 GDI** | `audio.rs` / `flac.rs` / `lyrics.rs` 只允许 std / cpal / symphonia；`scan.rs` 只允许 std + 元数据模块，**不得 use crate::ui / render / winapi** |
| 4 | **不顺手重构** | 只改与任务直接相关的行；不重排函数、不批量改名、不调格式。大规模重构需明确授权 |
| 5 | **不动这些目录/文件** | `.workbuddy/`、`target/`、`test_flac100/` |
| 6 | **一次提交只做一件事** | 功能、重构、格式化必须分开 |
| 7 | **先方案、后代码（默认）** | 除维护者明确说"直接改 / 立即修改 / 开始写代码 / 都可以"外，任何改动先出文字方案，确认后动代码 |
| 8 | **不设内存硬上限，禁止无界缓存** | 内存不作为验收门槛；但每个缓存必须写清"上限 + 失效规则"（§2.8）。省内存不是牺牲 UI 的理由，也不是写烂代码的理由 |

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

**冲突解释**：H1 = §1-7 的强化版；H2 = §1-4 的强化版；H7 是兜底。任务卡给了测试命令就跑那条，没给就跑 `cargo check` + `cargo test` 并回传退出码。

---

## 2. 开发规范

### 2.1 分层与依赖方向（按责任分层）

| 责任层 | 现有落点 | 允许依赖 | 不允许 |
|---|---|---|---|
| **domain**（数据与规则） | `state.rs` 的 `Track`/`Album`/`View`/排序/队列规则，`flac.rs` | std | UI、render、Win32、音频设备 |
| **application**（用例编排） | `app.rs` | domain、audio、library、persistence | `ui`、`render`、绘制 |
| **audio** | `audio.rs` | std、cpal、symphonia | UI、GDI、`State` |
| **library**（扫描与索引） | `scan.rs`、`scan_cache.rs`、`flac.rs` | std、flac | `State`、HWND、绘制 |
| **persistence** | `config.rs`、`scan_cache.rs` | std、flac | UI、Win32 |
| **ui**（命中 + 绘制） | `ui/*` | `state`（只读）、`layout`、`render`、`theme` | 写 `State`（OnPaint 消费标志除外）、文件 IO |
| **render**（像素唯一出口） | `render/*`、`theme.rs`、`layout.rs` | GDI/GDI+、`state`（只读） | 业务规则、文件扫描 |
| **platform/windows** | `main.rs`、`tray.rs` | winapi、nwg | 业务计算（只做消息与系统集成） |

**依赖单向向下**：`platform → ui → render → theme/layout`，`application → domain`；`ui` 不被 `domain` 依赖；`state ↔ app` 不互相引用（公共逻辑放 `state.rs`，`app.rs` 只编排）。

**现存越界（技术债，按 §10.2 P1-4 拆）**：`state.rs` 目前 `use crate::render::cover::{Cover, CoverDone, CoverJob}` 与 `use crate::edit_set_text`。这是事实描述，不是新代码的许可；新增逻辑不得再把 `State` 往 render / Win32 方向推。

**为什么不拆成八个顶层目录**：本项目约 1.24 万行、单人维护，目录分层的收益低于改动成本。责任边界靠本表与 review 守，见 §10.4。

### 2.2 命名约定

| 类别 | 规则 | 示例 |
|---|---|---|
| 模块 / 文件 | 小写下划线，按职责单数命名 | `player_bar.rs`、`elevate.rs` |
| 绘制函数 | `draw_<区域或对象>` | `draw_sidebar`、`draw_table_header` |
| 命中函数 | `hit_<同一区域>`，与 `draw_*` 同前缀 | `content::hit_rows` ↔ `draw_table` |
| 布局锚点 | 中心点 `*_c()`，矩形 `*_rect()` / `*_btn()` | `play_c()`、`sort_btn()` |
| 字形 | `glyph_<语义>` | `glyph_shuffle` 而非 `glyph_two_lines` |
| 颜色 | GDI 用 `c_*`，GDI+ 用 `g_*` / `ga()` | `c_text()`、`g_accent()` |
| 布尔 | 肯定式，禁止 `not_*` / `no_*` | `hover` |
| 状态字段 | 名词，不带类型后缀 | `queue_open`、`hover_btn` |
| 视图 | `View::<单数>` 是详情页，`View::<复数>` 是总览 | `View::Artist(i)` / `View::Artists` |

### 2.3 样式规范（单一出口）

| 维度 | 规范 | 出口 |
|---|---|---|
| 颜色 | `c_*`（GDI 文字）/ `g_*`（GDI+ 填充描边）/ `hov(a)`（ink 叠层）/ `ga(a, th().xxx)` | `theme.rs` |
| 字号 | `F_XS=11` / `F_SM=12` / `F_MD=13` / `F_LG=15` / `F_XL=20` / `F_XXL=28`，**下限 11** | `theme::scale` |
| 字重 | `W_REG=400` / `W_MED=500` / `W_SEMI=600` / `W_BOLD=700` | `theme::scale` |
| 圆角 | `R_SM=6` / `R_MD=8` / `R_LG=12` / `R_XL=16`；胶囊 = 高/2；不要 7/9/10/14/15 | `theme::scale` |
| 间距 | `S1..S6 = 4/8/12/16/24/32`；安全边距 24 | `layout.rs` |
| 图标 | 空心细描边 `icon_pen_line`（0.10·s，下限 1.4px，圆头圆角）；实心仅播放钮 | `render/gfx.rs` |
| 命中区 | ≥40×40（播放钮 42）；圆形用于图标，矩形用于行 | `ui/*::hit_*` |
| 悬停底盘 | 32×32 r8 走 `icon_slab`；列表行走 `row_backdrop` | `ui/player_bar.rs` / `ui/list.rs` |

#### 2.3.1 色板（冷中性）

| 角色 | 深色 | 浅色 | 用途 |
|---|---|---|---|
| `page` | `#101012` | `#F5F5F7` | 窗口底、内容区底 |
| `side` | `#17171B` | `#FAFAFC` | 侧栏面板 |
| `bar` / `menu` | `#1C1C21` / `#25252C` | `#FFFFFF` | 底栏卡片 / 弹层 |
| `text` | `#F2F2F5` | `#1D1D1F` | 主文字、行标题 |
| `text2` | `#D6D6DC` | `#333333` | 次级正文 |
| `dim` | `#9A9AA4` | `#6E6E73` | 次要信息、未选中导航 |
| `mute` | `#6A6A74` | `#8E8E93` | 第三级、表头 |
| `faint` | `#52525C` | `#AEAEB2` | 序号、计数、占位 |
| `accent` | `#FF5C72` | `#E83B50` | 主操作 / 当前选中 / 进度 |
| 分隔线 | `hov(10)` | `#E5E5EA` | 面板描边、分组线 |

**强调色只用于「主操作、当前选中、进度」三处**；时长、行尾图标、表头一律中性色。

#### 2.3.1.1 配色方案（Scheme）

设置页可以挑整套配色（铃音 / 椒盐那种做法）：`theme::SCHEMES` 里每套 = **主色 + 深/浅模式各自的整套面板色**。

| id | 名称 | 深色主色 | 浅色主色 |
|---|---|---|---|
| `coral` | 烈焰 | `#FF5C72` | `#E83B50` |
| `linden` | 椒盐 | `#B8D34A` | `#86A81E` |
| `mint` | 铃音 | `#35C7A8` | `#149C82` |
| `lilac` | 紫罗兰 | `#A78BFA` | `#7A5AE0` |
| `cobalt` | 靛蓝 | `#4C8DFF` | `#2C6CE0` |
| `sakura` | 樱粉 | `#FF7AA8` | `#E04F86` |

规则：

- 每套方案在深浅模式下分别提供面板底色；`page/side/bar/menu` 都按方案合成，不能只换按钮强调色。
- 中性色文字按深浅模式保持可读，并轻微向强调色协调；选中、悬停、控件与播放进度统一使用当前方案色。
- 设置页方案卡片必须同时按当前深浅模式预览底色、描边和选中态，不能固定取深色方案值。
- `theme::th()` **按值返回**一份合成后的调色板（强调色 + 全面板色已套好），所以 `th().accent` 这类老写法全部照常工作。
- `on_accent`（主色上的文字色）按主色明度自动选深/浅，不写死。
- 方案 id 存 `config.json` 的 `theme` 字段；启动时 `set_scheme_by_id` 还原，**按 id 匹配而不是下标**，方案顺序变了也不会指错。
- 深/浅切换（标题栏太阳/月亮）与配色方案是**两个独立维度**：深色模式 × 任一方案都成立。

#### 2.3.2 组件基准

| 组件 | 规格 |
|---|---|
| 顶栏 | 高 56；`● RustPlayer` 13/600；搜索胶囊 300×26 全圆（聚焦/悬停多一圈 2px 淡 accent 环） |
| 侧栏 | 宽 208；行高 32、缩进 10、圆角 8；图标 16 + 间距 8 + 文字 13 |
| 内容标题 / 表头 | 20/700；表头高 34，11/500，`faint` |
| 列表行 | 高 60；歌曲 / 歌手 / 歌单 / 设置文件夹行共用 `Layout::content_row` 的边距与宽度；缩略图 40 圆角 8；标题 15/600、副列 12/500；行底 1px `hov(7)` |
| 宫格卡片 | 封面 160–180 圆角 12；标题 13/500、副 11/400 |
| 悬浮底栏 | 高 64、左右各 10、底部 16、圆角 = 高/2；封面 44 圆角 8；曲名 13/600 |
| 菜单项 / iOS 开关 / 设置卡片 | 34 / 46×26 / 列表型设置行同列表高 60；主题方案卡独立宫格 |

#### 2.3.3 交互

| 交互 | 规范 |
|---|---|
| 悬停 | `control_fill`：静息无底 / 悬停 20 / 按下 30；列表行走 `row_backdrop` 四级权重 |
| 滚动 | 滚轮**立即到位**；缓动只留给滚动条拖拽与 A-Z 跳转 |
| 选中行 | 淡 accent 底（30 alpha）+ 标题变 accent |
| 已舍弃 | 真毛玻璃、内嵌字体、卡片缩放动效（宫格悬停 1.025 保留） |

#### 2.3.4 动效规范（2026-12-02 起：动画不再受限）

以前的「不跑路由过渡动画」是**省内存年代**的取舍，已经作废。现在所有动画都做，但必须**统一**：

| 项 | 规定 |
|---|---|
| 唯一时钟 | `src/anim.rs`：`now_ms` + `ease_out`（快进慢停，近似 `cubic-bezier(.22,1,.36,1)`）+ `progress(start, now, dur)` |
| 时长分级 | `D_TAP=140`（按下/悬停）· `D_POP=200`（浮层进入）· `D_PAGE=240`（页面切换）。**不要自己另定时长** |
| 时间驱动 | 动画按「已过毫秒 / 总时长」插值，**不按帧数** —— 60Hz 与 144Hz 屏幕时长一致 |
| 进度来源 | 一律 `State::step_anim` 推进（绘制函数不许改状态，§7.2）；有动画在跑时它返回 true，ticker 继续唤醒 |
| 落点 | 页面切换：内容区盖一层底色蒙版淡入；浮层：画完后盖底色蒙版淡入；按钮按下：整体缩到 0.97 再弹回；滚动/卡片缩放：`chase` 时间驱动；列表底部：page 色带渐隐 |
| 新增动画 | 先在 `anim.rs` 里定级别，再挂到 `step_anim`；不许在绘制里自己写计时器 |

> 底色蒙版淡入是刻意选的实现：GDI+ 里给每个图元加 alpha 很麻烦，盖一层底色蒙版一次搞定，视觉等价于「从背景里浮出来」。


### 2.4 四条军规（每条对应一次真实事故）

1. **绘制与命中必须用同一个 `Layout` 和同一份 `State`**。绘制函数里不写魔法坐标，矩形一律从 `layout.rs` 取。
2. **裁剪必须成对，且用 save/restore**。GDI+ 侧 `GdipSaveGraphics` / `GdipRestoreGraphics`（禁止 `GdipResetClip` 清掉调用方裁剪）；GDI 文字侧 `clip_push` / `clip_pop` 成对。主区视口统一走 `ui/scroll.rs::main_clip`。
3. **绘制顺序 = Z 序 = `hit_test` 询问顺序**：

   | 层（高 → 低） | 绘制位置 | 命中位置 |
   |---|---|---|
   | 关闭确认框（模态） | `paint_all` 最后 | `hit_test` 最前 |
   | 右键菜单 `ctx` | 菜单之后 | 菜单段 |
   | 播放队列弹窗 | 菜单之前 | 队列段 |
   | 沉浸页 | 整页覆盖 | 标题条优先，再 `immersive::hit` |
   | 排序下拉 | 底栏之后 | `content::hit_toolbar` 的 `menu` 分支 |
   | 标题条 / 底栏 / 侧栏 / 主区 | 常规顺序 | 依次询问，先截住先返回 |

   不能"优化"成按矩形互斥派发：底栏是覆盖式写入，搜索结果 / 设置页 / A-Z 是互斥提前返回。
4. **空字符串绝不能进 GDI 文本函数**。空 `Vec<u16>::as_ptr()` 是悬垂指针，`TextOutW` / `DrawTextW` / `GetTextExtentPoint32W` 即使 `cch=0` 也会碰它，进程在 `USER32.dll` 以 `0xC000041D` 退出。`gfx::text` / `text_center_y` / `text_w` 已判空；**新写的文本原语必须照做**。

### 2.5 资源与生命周期

- GDI/GDI+ 对象（pen / brush / path / bitmap）创建后必须释放；同一函数内成对写。
- **缓存持有的对象不许 Delete**：`gfx::solid_fill`、`gfx::gdi_brush`、`font_for`、渐变刷缓存返回的句柄归缓存所有；pen / path 由调用方成对删除。
- 长生命周期缓存（阴影九宫格、封面、`ImmBg`、`font_for`、量测/省略缓存）必须有失效或清空规则；`State` 派生缓存一律在 `rebuild_*` / `refresh_order` 里重建。
- `State` 不是 `Send`（含 `Rc`），只在 UI 线程访问；跨线程只传路径、`Track` 或原子量。
- `cpal::Stream` 由 `main` 的 `Output` 守卫持有，`Drop` 即停止输出；禁止 `Box::leak`。

### 2.6 禁止事项

- ❌ 在 `ui/` 里直接 `GdipCreatePen1(c_text(), …)` —— GDI+ 要 ARGB，用 `g_text()`。
- ❌ 在 `draw_*` 里写死行高 / 列宽 / 边距。
- ❌ 在 paint 流程中 `borrow_mut()` 改状态（用原子标志交给下一帧消费）。
- ❌ 新增依赖（当前只有 symphonia / cpal / native-windows-gui / winapi / winresource）。
- ❌ 删除或改写历史决策（§12）而不说明原因。
- ❌ 提交 `target/`、`.workbuddy/`、测试音频。
- ❌ 用 `index * row_h` 算行位置（分组后行高不统一，走 `rows` / `row_at` / `row_y`）。
- ❌ 音频回调里做 IO、等锁、分配、日志、UI 通知（§7.5）。
- ❌ 后台线程直接碰 `State` / `HWND` / GDI 句柄。
- ❌ 新增无上限的 `HashMap` / `Vec` 缓存（§2.8）。

### 2.7 两个 checklist

**新增页面（视图）**：

1. `state.rs`：`View` 加变体 → `refresh_order` 算 `order` → `uses_grid` / `rebuild_rows` 的 `grouped` / `rebuild_az` / `has_visible` 逐个判断。
2. `layout.rs`：加行表与按钮矩形。
3. `ui/<名字>.rs`：`draw_*` + `hit_*` 成对写；行优先复用 `ui/list.rs::track_row`。
4. `ui/mod.rs`：`mod` 声明（字母序）+ `hit_test` 按 Z 序插入。
5. `main.rs`：动作分支（按钮 id）+ `State` 字面量补字段 + Esc 回退。
6. 滚动上限、空态文案、A-Z 可用性、搜索是否生效 —— 逐条确认。
7. 文档：§3.1、§3.3、§9、§10.2。

**新增状态字段**：

1. `state.rs` 加字段（注释写"谁维护它"）。
2. `main.rs` 的 `State { … }` 字面量补默认值。
3. 派生值 → 挂进 `refresh_order`（或对应 rebuild）。
4. 影响外观 → 检查缓存 key（`ImmBg` / 封面 / 底栏）。
5. 点击态 → 加进 `HOVER_LEAVE` 清理列表。
6. 持有资源（`Receiver` / 句柄）→ 写清释放时机。

### 2.8 内存与性能纪律

**内存不设上限**。要求变成三条：

1. **每一 MB 都要用对地方**。"不限"不是留无界缓存、重复持有数据、写烂代码的理由。
2. **任何缓存必须回答四个问题**：谁分配？上限多少？什么时候失效？怎么测？答不出就不许加。
3. **不允许用体验换数字**：不为省内存砍掉必要的封面、阴影、过渡、动画；也不为省事把整张原图塞进内存。

| 项 | 规定 |
|---|---|
| 观测指标 | Working Set / Private Bytes / 峰值 / CPU / 帧耗时；`mem.rs` 打印峰值，`measure*.ps1` 做对比。**只观测，不设门槛** |
| 参考值 | 1440×900 下列表态约 7MB、宫格约 9MB、最小化约 2MB（随窗口与曲库变化，仅作回归对照） |
| 允许的缓存 | 后备缓冲（≈W×H×4）、封面（视口 ± 预取，24 张）、磁盘缩略图（50MB 字节上限 + 惰性淘汰）、沉浸背景（一张）、字体/画刷/渐变刷、量测与省略缓存（有上限，超限整体清空） |
| 禁止 | 整张原图解码后再缩小（必须 WIC 缩放解码）；重复缓存同一份数据；无上限 `HashMap`；整文件读入内存再解析；在绘制或音频回调里做重活 |
| 必须丢弃的时机 | 最小化到托盘（释放后备缓冲/沉浸背景，只留当前封面）、离开视口、切曲库、换主题 |
| 新增缓存自检 | 交付时写清"上限 + 失效 + 实测增量"；没测就写"未测" |

**性能同理**：以可复现的测量为准（滚动帧耗时、切页耗时、扫描耗时、空闲 CPU），不为"看起来优化了"增加状态机。宁可 200 行直白代码，不要 800 行"聪明"缓存。

---

## 3. 目录与文件组织

### 3.1 目录结构

```
src/
  main.rs        入口、无边框窗口、frame_proc / canvas_proc / edit_proc、搜索框子控件、全局静态、事件总调度
  anim.rs       统一动效时钟（时长分级 + 缓动 + 进度，§2.3.4）
  app.rs        扫描编排（begin_scan / apply_scan / load_cached_tracks）、播放控制、加/删文件夹
  state.rs       State + 曲库模型 + 视图/排序/队列/搜索/封面缓存 + 派生表重建 + 扫描任务句柄
  scan.rs        后台扫描线程（遍历 + 解析 + 原子进度 + 取消 + 删除计划）   ← 红线：零 UI / 零 Win32
  layout.rs      全部矩形与锚点（绘制与命中共用）+ 几何常量
  theme.rs       深浅两套主题、颜色助手、字号/圆角/间距标尺
  config.rs      配置读写（手写 JSON，tmp+rename 原子写）
  flac.rs        曲库元数据（FLAC 手写 + 其余 symphonia）  ← 红线：零 UI/GDI
  lyrics.rs      LRC 解析                                ← 红线：仅 std
  pinyin.rs      GB2312 首字母（GetProcAddress 取 API）
  audio.rs       解码线程 + cpal 输出 + 音频时钟          ← 红线：仅 cpal/symphonia
  mem.rs         内存峰值打印与工作集收缩
  scan_cache.rs  扫描指纹缓存（scan.bin，SCN3）
  tray.rs        系统托盘 + 全局媒体键（窗口过程只记动作，Notice 回流主循环）
  render/
    mod.rs       整帧/脏矩形合成、BackBuffer、面板裁剪
    gfx.rs       GDI+ 绑定、字体、文本、省略、画刷缓存、描边笔、字形、封面绘制
    elevate.rs   阴影唯一出口（九宫格贴图缓存）
    cover.rs     封面解码线程（WIC 缩放 + 磁盘缩略图缓存）
  ui/
    mod.rs       Hit 结构 + hit_test 协调器（顺序即行为契约）
    top_bar.rs   标题条、搜索胶囊、扫描进度、主题/窗口按钮
    sidebar.rs   导航、文件夹、设置入口
    content.rs   页面分派 + 库头 + 空态 + A-Z + 定位 + 全部命中函数
    library.rs   歌曲表 / 宫格 / 专辑列表 / 队列页
    search.rs    搜索结果页
    settings.rs  设置页（文件夹增删 + 重扫/取消 + 统计）
    playlists.rs 歌单总览 + pl_pill / pl_head
    artists.rs   歌手总览页
    selbar.rs    多选浮动条
    list.rs      歌曲行（TrackRow / RowIcon / row_backdrop）
    cards.rs     宫格卡片
    scroll.rs    视口裁剪 + 滚动条
    ctx.rs       行右键菜单
    player_bar.rs 底栏（实时进度、传输键、音量、模式）
    queue.rs     播放队列弹窗（含拖拽重排与落点线）
    immersive.rs 沉浸页：模糊背景 + 歌词 + 页内命中
    mini.rs      迷你窗
    confirm.rs   关闭确认模态
build.rs         把 assets/icon.ico 编译进 PE 资源段（RT_ICON）
assets/icon.ico  仅图标资源
```

> `ui/content.rs` 是"页面集合"，新增页面不要再塞进去：起 `ui/<新页面>.rs`，并在 §3.3 与 §9 登记。

### 3.2 新增文件放哪里

| 我要加的东西 | 放哪 | 备注 |
|---|---|---|
| 新页面 / 新面板 | `ui/<名字>.rs` + `ui/mod.rs` 声明 + `hit_test` 按 Z 序插入 | `draw_*` 与 `hit_*` 成对 |
| 新绘制原语 | `render/gfx.rs` | 只画，不读 `State`；文本原语必须判空 |
| 新阴影 / 渐变 / 贴图缓存 | `render/` 下新文件 | 参考 `elevate.rs`；必须写上限 |
| 新数据字段 / 派生缓存 | `state.rs` | 派生缓存必须在对应 `rebuild_*` 重建 |
| 新几何锚点 | `layout.rs` | 命名见 §2.2 |
| 新配色 / 透明度 | `theme.rs` | 深浅两套都要给值 |
| 新的平台绑定 | `main.rs` 顶部 extern 或 `render/gfx.rs` | extern 集中 |
| 纯算法（无 UI、可单测） | 根目录新模块（`pinyin.rs`、`scan.rs`） | 零 UI 依赖 |
| 后台任务 | 根目录新模块 + `State` 挂 `Receiver` | 只传 `Send` 数据 |

### 3.3 模块规模

> 行数为实测值（`Get-Content | Measure-Object -Line`，允许 ±5 漂移）。**不要照行数判断职责**，职责看第三列。

| 文件 | 行数 | 处理 |
|---|---|---|
| `main.rs` | 2279 | 只允许新增平台绑定与事件分支；不往闭包里塞业务计算 |
| `state.rs` | 1788 | 数据模型集中；新增字段前确认不是派生值；禁止加文件 IO / 绘制 |
| `render/gfx.rs` | 808 | 字形 17 个，到 20 个时拆 `render/glyph.rs` |
| `ui/content.rs` | 601 | 页面分派 + 库头 + 空态 + A-Z + 定位 + 命中函数；新页面另起文件 |
| `layout.rs` | 596 | 只放几何，不放状态 |
| `config.rs` | 511 | 手写 JSON + 原子写 |
| `ui/library.rs` | 486 | 表 / 宫格 / 专辑列表 / 队列表 |
| `flac.rs` | 420 | 元数据解析（零 UI/GDI） |
| `app.rs` | 400 | 扫描编排 + 播放控制；不得 use `ui` / `render` |
| `audio.rs` | 396 | 解码线程 + cpal + 时钟（仅 cpal/symphonia） |
| `ui/immersive.rs` | 362 | 沉浸页；`draw_*` 只读 `&State` |
| `tray.rs` | 349 | 托盘 + 媒体键 |
| `scan.rs` | 237 | 后台扫描 + 删除计划（纯函数） |
| `ui/player_bar.rs` | 227 | 底栏绘制 + 命中 |
| `render/cover.rs` | 220 | 封面解码线程 + 磁盘缩略图 |
| `render/mod.rs` | 204 | 整帧 / 脏矩形 / 面板裁剪 |
| `ui/settings.rs` | 203 | 设置页 |
| `ui/top_bar.rs` | 202 | 标题条 / 搜索胶囊 / 扫描进度 |
| `ui/sidebar.rs` | 195 | 侧栏 |
| `theme.rs` | 188 | 深浅两套 + 标尺 |
| `ui/queue.rs` | 169 | 队列弹窗 |
| `scan_cache.rs` | 156 | scan.bin（SCN3） |
| `ui/list.rs` | 155 | 歌曲行唯一出口 |
| `render/elevate.rs` | 147 | 阴影唯一出口 |
| `ui/mini.rs` | 146 | 迷你窗 |
| `ui/playlists.rs` | 143 | 歌单总览 + 复用件 |
| `ui/confirm.rs` | 122 | 关闭确认 |
| `ui/search.rs` | 98 | 搜索结果页 |
| `lyrics.rs` | 96 | LRC（仅 std） |
| `ui/mod.rs` | 93 | `Hit` + `hit_test` |
| `pinyin.rs` | 86 | GB2312 首字母 |
| `ui/ctx.rs` | 76 | 行右键菜单 |
| `ui/artists.rs` | 61 | 歌手总览 |
| `ui/cards.rs` | 58 | 宫格卡片 |
| `ui/selbar.rs` | 52 | 多选浮动条 |
| `mem.rs` | 36 | 内存峰值打印 |
| `ui/scroll.rs` | 28 | 视口裁剪 + 滚动条 |

**拆文件规则**：一次只拆一个，该轮不夹带行为改动，拆完 `cargo check` 到 0/0。检查点：`pub(crate)` 可见性、`use` 路径、`mod` 层级、调用点。

---

## 4. 构建与验证

```bash
cargo check                     # 每次改完必跑，交付标准 0 error 0 warning
cargo test                      # 纯逻辑单测（state / scan）
cargo build                     # 需要实际跑程序复现时
cargo run --release             # 维护者的实机验收，Agent 不代替下结论
cargo run --release -- "D:\Music\某目录"   # 追加曲库（写回配置，同步扫描后立即播）
```

- 配置与缓存目录：`%APPDATA%\RustPlayer\`（`config.json` / `scan.bin` / `thumbs\` / `crash.log` / `tray.log`）；想从零验证就整个删掉。
- **PowerShell 坑**：`cargo` 输出走 stderr，`2>&1` 会让 pwsh 抛 `NativeCommandError` 并把 `$LASTEXITCODE` 变 1。写法：`cargo check --color never *> check.log; "EXIT=$LASTEXITCODE"`，读日志尾部后删除。
- **不跑 `cargo fmt --check`**：现有代码是手写对齐风格，rustfmt 会产生全仓 diff，违反 §1-4。新代码只要求保持文件内既有风格。
- 交付标准：`cargo check` 0 error 0 warning + `cargo test` 全绿。
- 静态自检（不替代编译）：grep 校验调用点、括号平衡、`use` 路径存在性、新字段是否漏进 `State` 字面量。

---

## 5. 提交流程与代码审查

### 5.1 提交前自查

1. `cargo check` 干净，`cargo test` 全绿。
2. 本轮只做一件事，diff 里没有无关格式化。
3. 改绘制 → 命中同步；改布局 → 滚动上限/命中区同步。
4. 改状态字段 → 派生表重建、缓存 key、`HOVER_LEAVE` 清理。
5. 新增缓存 → §2.8 四问答得出。
6. 文档：§3.1 / §3.3 / §9 / §10 是否更新。
7. 过一遍 §11 受影响的条目（或明确写"未实机"）。

### 5.2 提交信息

```
<scope>: <做了什么>

<为什么 / 影响面，可选；超过 3 行才写>
```

`scope` 用文件或领域（`ui/player_bar`、`render/gfx`、`state`、`scan`、`docs`）。禁止 `fix bug` / `update` / `优化`。

### 5.3 审查顺序

| 顺序 | 看什么 | 判定 |
|---|---|---|
| 1 | 依赖红线 | 纯模块是否被污染；下层是否 use 上层；后台线程是否碰 `State`/HWND |
| 2 | 绘制 ↔ 命中 ↔ 布局 同源 | 魔法坐标或一方漏改即打回 |
| 3 | 颜色空间 | GDI `c_*`，GDI+ `g_*`/`ga()` |
| 4 | 裁剪配对与 Z 序 | save/restore 成对；绘制顺序 = hit_test 顺序 |
| 5 | 资源释放 | pen/path/bitmap 成对删除；缓存句柄不 Delete |
| 6 | 文本安全 | 所有文本入口过了空串早退 |
| 7 | 实时安全 | 音频回调无锁 / 无 IO / 无分配（§7.5） |
| 8 | 内存归属 | 新缓存有上限与失效规则（§2.8） |
| 9 | 派生数据 | 新字段是否派生值、是否挂进 rebuild |
| 10 | 命名与重复 | 是否又复制了一份 `row_backdrop` / `icon_slab` / `main_clip` |

### 5.4 分支与合并

- 单人维护：小改直接提交 `master`；单轮 > 300 行或涉及拆文件时开分支，`cargo check` + `cargo test` 通过再合并。
- 禁止 force-push `master`；禁止 `--amend` 已推送的提交。

---

## 6. 文档维护

### 6.1 三份文档的分工

| 文件 | 只写什么 | 禁止写什么 |
|---|---|---|
| `AGENTS.md`（本文件） | 规范、架构、约定、陷阱、代码地图、路线、决策 | 用户教程、逐条任务勾选、变更日志 |
| `README.md` | 是什么 / 怎么跑 / 配置格式 / 交互速查 | 开发约定、架构说明、待办 |
| `TODO.md` | 任务勾选状态 + 一行结论 | 规范条文（冲突以本文为准） |

- 规范按"当前状态"描述，不写成变更日志；**不要往文末追加"本次修改说明"**，改哪节就改哪节，保持整篇自洽。
- 需要补充规范就在对应 § 加小节，不新建 `docs/*.md`。
- 代码注释引用文档一律写 `AGENTS.md §x`。
- 正文不写死行号（重构后必过时），用「文件 + 函数名」定位；只有 §3.3 允许写实测行数。
- 历史过程看 `git log`；本文件只描述"现在是什么样"。

### 6.2 什么时候必须更新

| 改动 | 必须更新 |
|---|---|
| 新模块 / 新文件 / 拆文件 | §3.1、§3.3、§9 |
| 分层依赖或红线变化 | §2.1、§7 |
| 新的绘制/命中/缓存机制、新的崩溃教训 | §8；能升级为规则的同步进 §2.4 / §2.8 |
| 完成 §10.2 的一条 | §10.1 现状 + `TODO.md` 勾选 |
| 新增/删除依赖 | §2.6、§10.3、README 依赖表 |
| 新增决策 / 明确不采纳 | §12 / §10.4 |
| 新的排查方法 | §14 |

### 6.3 责任

- **维护者**：版本号、`cargo run --release` 实机验收、最终接受/驳回、维护 §12。
- **接手 Agent**：每轮检查 §6.2；改完代码不改文档视为未完成。不写"已完成"这类无信息量状态；**没实机验过的必须写"未实机"**。
- **任务状态由 `TODO.md` 独占**：完成即勾选并写一行结论；§10.2 只维护优先级与验收标准。

---

## 7. 架构要点

### 7.1 线程模型

| 线程 | 拥有 | 通信 |
|---|---|---|
| UI 线程 | `Rc<RefCell<State>>`、所有 GDI/GDI+ 句柄 | 收 `CoverDone`、收 `scan::Outcome`、读 `Audio.shared` 原子量 |
| 扫描线程（一次性） | 目录遍历 + 元数据解析 + `scan.bin` 读写 | 只读磁盘；进度写 `Arc<Progress>` 原子量，结果走 `mpsc`（`Outcome` 全 `Send`） |
| 封面线程 | WIC 解码 + 缩略图文件读写 | `Sender<CoverJob>` → `Receiver<CoverDone>` |
| 音频解码线程 | symphonia 解码器、`Conv` 重采样器 | `Arc<Shared>` 原子量 + `Condvar` |
| 音频回调线程（cpal） | 无（只读 `Shared`） | `try_lock` 取样本，拿不到就填静音（§7.5） |
| Ticker 线程 | 无 | 轮询：`sleep(16ms if busy else 40ms)` → `InvalidateRect` |

- 封面创建/释放只有 `State::sync_covers` 一个入口（每帧调用），离开视口即释放。
- 播放进度由 UI 每帧轮询原子量，不靠回调推 UI。
- UI 线程不扫盘：`load_cached_tracks` 只读一个 `scan.bin`（毫秒级），`apply_scan` 只做内存合并 + `rebuild_albums` / `refresh_order`。
- 扫描期间 Ticker 以 25Hz 只脏标题条（进度文字 + 2px 线），不重画列表。
- Ticker 无退出条件、空闲也每 40ms 唤醒；改造见 §10.2 P1-5。

### 7.2 绘制管线

```
paint_all
  bg_fill（渐变或纯色）
  ├─ draw_titlebar       （品牌 / 扫描进度 / 搜索胶囊 / 窗口键）
  ├─ draw_sidebar
  ├─ draw_main           （settings | playlists | grid | track_list | search）
  ├─ draw_bar_chrome / draw_bar_live
  ├─ draw_menu
  ├─ queue::draw
  ├─ draw_bar_menu
  ├─ ctx::draw
  └─ confirm::draw       （模态，最顶层）
```

`paint_panels` 按四个面板（标题条/侧栏/主区/底栏）与脏矩形求交；弹层在增量路径里补画。

**两条硬规则**：
1. 面板矩形不得重叠（`side_panel` / `main_panel` 从 `side_y` / `main_y` 起）。
2. 面板重绘必须裁到自身矩形（`render::clip_panel`）：GDI 侧 `clip_push`，GDI+ 侧 `GdipSaveGraphics + GdipSetClipRect`。`elevate` 的阴影画在卡片外 6px，不裁会越过边界。

### 7.3 数据模型

- `State.tracks` 是唯一真源，派生缓存与重建入口：

  | 缓存 | 内容 | 重建者 |
  |---|---|---|
  | `order` | 当前视图的 track 下标 | `refresh_order` |
  | `rows` / `row_y` / `rows_h` | 列表行表（含分组标题行） | `rebuild_rows`（由 `refresh_order` 调） |
  | `album_order` / `albums` | 专辑总览与聚合 | `rebuild_albums` + `rebuild_album_order` |
  | `artists` | 歌手总览 `(显示名, 曲目数)` | `rebuild_artists` |
  | `folders` | 侧栏文件夹分组 | `rebuild_folders` |
  | `az` | A-Z 可用字母位图 | `rebuild_az` |
  | `search_hits` | 搜索命中下标 | `rebuild_search` |

  **任何影响筛选 / 排序 / 搜索 / 曲库的操作都走 `refresh_order()`**。

- **播放队列 = 从某个列表开始播放时的快照**。只有四种情况改写：点「播放全部」、双击队列外的歌、队列弹窗拖拽重排、切到随机模式（洗当前队列）。切视图 / 换排序 / 改搜索 / 退出随机都不动队列。
- `PlayMode`：`Loop`（默认）/ `Single` / `Shuffle`；旧值 `"sequential"` 读入归 `Loop`。
- **排序与 A-Z 栏同尺**：`sort_bucket` 返回 `(首字母桶, 小写全文)`；中文走 `pinyin::initial_of`，非汉字落 `#`。
- **列表行高不统一**：歌手排序会插 34px 的 `Row::Header`。滚动上限、命中、定位、A-Z 跳转必须走 `rows` / `row_y` / `rows_h` / `row_at` / `row_of_track`。
- **自建歌单**：`cfg.playlists` 存绝对路径；三视图 `Playlists` / `Playlist(pi)` / `PlaylistAdd(pi)`；改名复用搜索框的真 `EDIT`。
- **歌手**：`artists` 由 `norm_artist` 归并（「王力宏&章子怡」「A feat. B」归主唱），空值显示「未知歌手」。
- **下标即稳定句柄（槽位不回收）**：`State.alive` 与 `tracks` 等长。删除只把槽位置 `false` 并清空重字段，`current` / `queue` / `recent` / `sel` / `ctx` 只摘死亡项、**从不重排**，所以引用永远指向同一首歌。规则：新增一律走 `push_track`；遍历全库一律 `filter(is_alive)`；用户可见计数用 `alive_count()`，**不要用 `tracks.len()`**。真正回收只发生在 `reload_library` 与下次启动。

### 7.4 音频时钟

- `Shared::elapsed` 是已播放的交错采样数，`elapsed_ms() = elapsed * 1000 / (out_rate * out_ch)`。禁止 `/88_200`、`/44_100` 这类写死采样率的换算。
- `Shared::total_out` 是解码侧已产出的交错采样数（含 seek 偏移）；`finished()` = `playing && ended && total_out > 0 && elapsed >= total_out`。用采样数判断放完比用元数据时长可靠（mp3 无 Xing 头时长是估算的）。
- seek：UI 写 `seek_req`（`NO_SEEK = u64::MAX`），解码线程 `swap` 后 `seek(Accurate)`，再 `decoder.reset()` + `conv.reset()` + 清 ring + 重置 `elapsed` / `total_out`。
- 输出采样率/声道来自 `default_output_config()`，不是硬编码。

### 7.5 音频实时安全（目标态，P0-3）

音频回调是实时上下文，任何一次不可预测的等待都会变成爆音或掉块。

| 规则 | 说明 |
|---|---|
| 不执行 IO / 日志 | 状态只能通过原子量回传 |
| 不等锁 | 目标无锁 SPSC（原子游标 + 定长缓冲）；过渡期允许 `try_lock`，失败填静音并计数 |
| 不分配 | 不 `Vec::push`、不 `format!`、不扩容 |
| 不等解码线程 | 缓冲空就填静音，`underruns` 自增 |
| 不碰 UI | 错误用原子错误码交给下次绘制消费 |

**现状**：回调只做 `try_lock` + `copy_from_slice`，拿不到锁就填静音并计 `underruns`；不再有 `Condvar`；解码侧等空间时只 `sleep` 退让、不持锁。`cpal::Stream` 由 `main` 的 `Output` 守卫持有，`Drop` 即停流。设备/初始化错误写 `Shared::err`（`ERR_NO_DEVICE` / `ERR_OPEN` / `ERR_STREAM`），UI 在下一帧取走并显示在标题条。

**错误反馈要求**：设备初始化失败、设备中途失效、解码失败，必须在界面上有一次明确提示，不能静默。

### 7.6 扫描与曲库同步

```
begin_scan(paths) ──spawn──> scan::run(paths, known, progress)
                                  │ 枚举 → 比指纹 → 只解析变化的
                                  └─ mpsc::Outcome ─> State::poll_scan
                                                        │
                                                 app::apply_scan
                                                 （纯内存：增 / 改 / 删 + 重建派生表）
```

- **唯一入口** `app::begin_scan`；已在扫时新请求进 `pending_scan`，本轮结束由 `apply_scan` 自动补跑。
- **删除范围**：只删"本次扫描根目录下、磁盘上已不存在"的曲目（`scan::planned_removals`）。命令行/拖入的单文件不在任何根下，不会被误删。
- **指纹**：文件大小 + mtime(秒)；同秒等大小替换会漏判（极罕见）。
- **缓存**：`scan.bin`（SCN3）只是缓存；启动先读它秒填曲库，再后台校准。删掉的文件可能闪现到校准结束。
- **取消**：`Progress.cancel` 置位后，枚举阶段直接放弃（不删歌）；解析阶段已完成部分照常交回。
- **结果一次性合并**，不边扫边追加（封面已按稳定专辑身份缓存，曲库变动不再整屏重解）。

### 7.7 持久化

- `config.json` 手写 JSON：扁平对象 + `folders` / `playlists` / `plays` / `queue` 数组；BOM 兼容、缺字段走默认、损坏整份回退默认。
- **原子写**：先写 `config.json.tmp` → `rename` 覆盖；rename 失败才退回直写并清理 tmp。
- **存路径不存下标**：`playlists` / `plays` / `queue` 全存绝对路径，重扫后不会错位。
- 结构变化要兼容旧版本（新字段必须有默认值，改名要读旧键）。
- 磁盘操作不进绘制流程；耗时写入移出 UI 线程。

---

## 8. 关键机制与已知陷阱

1. **GDI vs GDI+ 颜色**：GDI 要 `COLORREF`（`c_*`），GDI+ 要 ARGB（`g_*`/`ga()`）。把 `c_faint()` 传给 `GdipCreatePen1` 会画出透明笔。
2. **混用 DC 时画 GDI 文字前必须 `GdipFlush`**：GDI+ 批处理可能晚于 `TextOutW` 执行，把文字整块盖掉。
3. **裁剪不可嵌套覆盖**：内部 `GdipSetClipPath` 后若 `GdipResetClip`，会把调用方视口裁剪清掉。必须 save/restore。
4. **文字不吃 GDI+ 裁剪**：`TextOutW` 只认 DC 区域，滚动容器必须 `clip_push` / `clip_pop`。
5. **垂直居中只能用 `DT_VCENTER`**：用 `cy + 0.36·size` 猜基线会让全项目文字一起偏。
6. **Z 序**：搜索框是真 `EDIT` 子窗口，必须 `SetWindowPos(HWND_TOP)`；frame `WS_CLIPCHILDREN`，canvas `WS_CLIPSIBLINGS`。
7. **hover 清理**：nwg 无 `OnMouseLeave`，靠 `TrackMouseEvent(TME_LEAVE)` + `HOVER_LEAVE` 原子标志由 paint 消费；新增悬停字段必须加进清理列表。
8. **脏矩形漏侧栏**：`side_panel.right == main_panel.left`，相交判断认为不相交，必须显式 `redraw_side`。
9. **双击自己计时**：窗口类无 `CS_DBLCLKS`，用 `GetDoubleClickTime()` + `now_ms()`。
10. **改 `row_h` / `card_h` / `head_h`** 会连带改滚动上限与命中区：绘制、`grid_content_h`、`hit_rows` 三处都要看。
11. **缓存 key 漏项**：`ImmBg` / 封面少一个状态就会"点了不重绘"。
12. **`static mut` 别取引用**：`Option<String>.take()` 会触发 `static_mut_refs`，一律用 `Mutex<Option<_>>`。
13. **空串崩溃**：见 §2.4-4，`0xC000041D` + 事件日志"错误模块 USER32.dll"就是它。
14. **缓存句柄所有权**：`solid_fill` / `gdi_brush` / `font_for` 返回的句柄归缓存，调用方 Delete 会随机崩。
15. **量测/省略缓存会膨胀**：`MEASURE` 到 8192、`ELLIPSIS` 到 2048 整体清空；改键结构时两个阈值一起看。
16. **删除曲目不要重排下标**：`kill_tracks_by_path` 只把 `alive[i]` 置 false 并清空字段，引用容器只摘死亡项。任何"按路径重映射所有下标"的写法都不要再加回来——那是错误高发区。新增曲目必须走 `push_track`（同时维护 `alive`）。
17. **音频回调不能等锁**：回调用 `Mutex::try_lock`，拿不到就把整块填静音并计入 `underruns`；解码侧等空间只 `sleep` 退让、不持锁。回调里也不要 `notify_all`（Condvar 唤醒内部要拿锁）。
18. **`cpal::Stream` 必须有人持有**：`Box::leak` 会导致无法停流、无法换流；现在由 `main` 的 `Output` 守卫持有，drop 即停。
19. **后台线程不许碰 `State`**：`State` 不是 `Send`（含 `Rc`/句柄）；扫描只产出 `Track` / 路径，合并在 UI 线程。
20. **"没扫到"不等于"要删"**：先用 `under_roots` 判断路径是否在本次扫描根下，否则拖入的单文件会被误删。
21. **沉浸页的标题条只能画窗口键**：`draw_immersive` 负责页面自己的左上「返回」（id 47）/ 右下「收起」（id 9），而 `draw_titlebar` 在它之后执行；如果品牌名/状态行照常画，会正好压在返回键上，用户以为"没有返回"。所以标题条的品牌、状态行、扫描进度线一律 `if !s.immersive`。
22. **每个弹层按自己的开关补画**：`paint_panels` 里 `draw_bar_menu` 曾错误地挂在 `s.ctx.is_some()` 上——「更多」菜单开着时，任何一次局部重绘都会把它擦掉、下一帧再画回来，肉眼就是持续闪烁。规则：`if s.<自己的开关>`；同时把它加进 OnPaint 的 `full` 条件。
23. **`WM_RBUTTONDOWN` 的 lParam 已经是客户区坐标**：再调 `ScreenToClient` 会按窗口位置平移一次，命中点整体跑偏，表现为"右键点好几次才出菜单"。只有 `WM_NCHITTEST` 的 lParam 是屏幕坐标。
24. **迷你模式下命中必须早退**：非控件区域要直接返回空命中，不能继续走完整 `hit_test`。340×120 里完整布局的所有矩形叠在一起，会误中窗口键 / 列表行，看起来就是"点一下卡死"。

---

## 9. 代码地图

| 想改 | 去哪 |
|---|---|
| 窗口 / 消息循环 / 搜索框子控件 | `main.rs`：`frame_proc`、`canvas_proc`、`edit_proc`、`make_frameless` |
| 事件总调度 | `main.rs` 的 `full_bind_event_handler` 闭包 |
| 尺寸与锚点 | `layout.rs` |
| 命中测试顺序 | `ui/mod.rs::hit_test`（顺序即行为契约） |
| 列表容器 / 表头 / 定位键 | `ui/library.rs`：`draw_table`、`draw_table_header`、`draw_locate` |
| 歌曲行 | `ui/list.rs`：`track_row`、`TrackRow`、`RowIcon`、`row_backdrop` |
| 滚动条 / 视口裁剪 | `ui/scroll.rs`：`bar`、`main_clip` |
| 宫格 / 卡片 | `ui/library.rs::draw_grid`、`ui/cards.rs::card` |
| 专辑页 / 专辑列表 | `ui/library.rs::draw_track_list` 的 `View::Album` 分支、`draw_album_list` |
| 歌单三页 | `ui/playlists.rs`；逻辑在 `state.rs::new_playlist` / `delete_playlist` / `rename_playlist` / `toggle_playlist` / `remove_from_playlist` |
| 歌手两页 | `ui/artists.rs`；详情走 `ui/library.rs::draw_track_list`；数据在 `rebuild_artists` |
| 搜索 / 设置 | `ui/search.rs` / `ui/settings.rs` |
| 迷你窗 / 确认框 / 多选条 | `ui/mini.rs` / `ui/confirm.rs` / `ui/selbar.rs` |
| A-Z 索引 | `ui/content.rs`：`AZ_LETTERS`、`draw_az_rail`、`az_jump`；可用位图由 `rebuild_az` 算 |
| 库头 / 播放全部 / 排序 / 视图切换 | `ui/content.rs::draw_library_header`、`draw_play_all` |
| 侧栏 / 底栏 | `ui/sidebar.rs::draw_sidebar` / `ui/player_bar.rs` |
| 队列弹窗 / 重排 | `ui/queue.rs`；重排在 `state.rs::move_queue` |
| 右键菜单 | `ui/ctx.rs`（`ITEMS` + `draw` + `hit` + `copy_text`） |
| 沉浸页 / 歌词 | `ui/immersive.rs`；歌词推进在 `state.rs::step_anim` |
| 字体 / 文本 / 省略 / 画刷缓存 | `render/gfx.rs`：`font_for`、`text`、`text_center_y`、`text_w`、`ellipsize`、`label*` |
| 字形（17 个） | `render/gfx.rs::glyph_*`（行尾叉/加号/对勾在 `ui/list.rs`） |
| 整帧 / 脏矩形 / 面板裁剪 | `render/mod.rs`：`paint_all`、`paint_panels`、`clip_panel` |
| 阴影 / 封面解码 | `render/elevate.rs` / `render/cover.rs` |
| 状态 / 排序 / 队列 / 搜索 / 派生表 | `state.rs`：`refresh_order`、`rebuild_*`、`play_all`、`insert_next`、`move_queue`、`drop_tracks_by_path` |
| 扫描本身 | `scan.rs`：`spawn`、`run`、`collect_audio`、`planned_removals`、`Progress`、`ACTIVE` |
| 扫描编排 | `app.rs`：`begin_scan`、`scan_now`、`apply_scan`、`load_cached_tracks`、`rescan_library`、`reload_library` |
| 播放控制 / 加文件夹 | `app.rs`：`play_at`、`toggle_play`、`step_track`、`want_set`、`add_folder` |
| 托盘 / 媒体键 | `tray.rs` |
| 配置读写 | `config.rs` |
| 配色 / 标尺 | `theme.rs`：`DARK_T`、`LIGHT_T`、`th()`、`c_*`、`g_*`、`hov`、`scale`、`SCHEMES`（配色方案） |
| 设置页 | `ui/settings.rs`：根列表 + 子页面（扫描音乐 / 主题 / 播放 / 关闭窗口）；子页号在 `State::settings_page` |
| 动效时钟 | `anim.rs`：`now_ms`、`ease_out`、`progress`、`D_TAP` / `D_POP` / `D_PAGE`（§2.3.4） |
| 音频（时钟 / seek / 重采样） | `audio.rs`：`Shared`、`Ring`、`Conv`、`decoder_thread`、`start_audio` |
| 内存峰值 / 工作集 | `mem.rs` |

**按钮 id（`Hit.btn`）**：1 播放/暂停、2 上一首、3 下一首、4 专辑页播放全部、5 队列弹窗、6 视图切换、7 排序、8 主题、9/14/37 沉浸、10..12 窗口键、13 标题拖拽、17..19/21 设置根页行、20 加文件夹、22 重扫（扫描中=取消）、23 设置返回、26 搜索框、27 播放全部（库头）、28 文件夹折叠、29 定位、30 专辑返回、33/34 关队列、36 播放模式、38 沉浸页进度、39 沉浸页歌词行、40..46 歌单页动作、47 沉浸返回、50..53 右键菜单项、54/55 菜单内空白/菜单外、56..58 关闭行为、60..63 多选条、64/65 队列移除与清空、66 ReplayGain、70..73 确认框、80..83 迷你窗、84..89 主题格悬停（**选择走 `Hit.scheme`，不占 btn id**）。

> **id 已经不够用了**：新增可点击元素优先给 `Hit` 加专用字段（`Hit.menu`、`Hit.scheme` 就是这么来的），不要再分配 btn id。24..29 曾经撞上 26/28/29，点侧栏文件夹会变成切主题（§8-25）。

**导航 id**：1 全部歌曲、2 歌手、3 专辑、4 最近播放、5 歌单、6 队列、7 设置。

---

## 10. 现状、路线与技术债

### 10.1 现状

| 能力 | 状态 | 说明 |
|---|---|---|
| 播放 | 已实机 | 多格式、自适应采样率/声道、自动续播、进度拖拽、模式三态 |
| 队列 | 已实机 | 快照语义；拖拽重排；重启恢复 |
| 曲库 | 已实机；扫描已改后台，待复验 | 多文件夹扫描、专辑聚合、歌手列表、A-Z、搜索；扫描期间窗口可操作 |
| 重扫同步 | 待实机 | 增/改/删三路已通；删到当前曲会停播；启动也走同步 |
| 扫描后台化 | 待实机 | 线程 + 原子进度 + 取消；标题条显示进度 |
| 歌单 / 右键菜单 / 歌手页 / 多选 / 迷你窗 | 待实机 | 过 check，未逐项实机复验 |
| 托盘 + 媒体键 | 部分实机 | 普通权限下 `NIM_ADD` 被本机环境拒绝；管理员可用；失败降级为最小化 |
| 音频实时安全 | 已实现，待实机 | 回调 `try_lock` 不等锁；`Stream` 由 `Output` 持有；设备/解码错误显示在标题条 |
| 内存 | 不设门槛 | 列表态约 7MB / 宫格约 9MB / 最小化约 2MB（参考值） |

> 判定口径：「已实机」= 维护者跑过 `cargo run --release` 并反馈可用；「待实机」= 只过了 `cargo check` + `cargo test`。不把「待实机」写成「已完成」。

### 10.2 路线图

#### P0 — 基础不出错

| # | 事项 | 验收标准 | 状态 |
|---|---|---|---|
| P0-1 | 重扫差异同步 | 增/改/删后重扫，列表与磁盘一致；删掉正在播的歌会停播且不错位 | 已完成，待实机 |
| P0-2 | 扫描后台化 | 1000 首目录扫描时窗口可拖动、可取消、有进度 | 已完成，待实机 |
| P0-3 | 音频回调实时安全 + 生命周期 | 回调 `try_lock` 不等锁、无 IO、无分配；`Stream` 由 `Output` 持有；设备失效有提示 | 已完成，待实机 |
| P0-4 | 错误可见 | 打开设备 / 打开流 / 打开文件 / 探测格式 / 建解码器失败，都在标题条提示一次 | 已完成，待实机 |

#### P1 — 数据不再错位

| # | 事项 | 验收标准 | 状态 |
|---|---|---|---|
| P1-1 | 稳定 ID | 排序/删除/重扫后队列、选中、当前曲不指向别的歌 | 已完成「槽位稳定」，待实机；强类型 `TrackId` 暂缓（下标已稳定，收益低于改动量） |
| P1-2 | 专辑聚合加专辑艺人 | 同名不同艺人不合并；`Album` 显示正确艺人 | 已完成，待实机 |
| P1-3 | 封面缓存与 `album_idx` 解耦 | 曲库变动后封面不整屏重解 | 已完成，待实机 |
| P1-4 | State 边界 | `state.rs` 不再 use `render::cover` / `edit_set_text`；`PlaybackState` 可独立 | 未开始 |
| P1-5 | Ticker 事件驱动 | 空闲（暂停且无封面任务）时 CPU ≈ 0 | 未开始 |
| P1-6 | 测试补齐 | 扫描增删改、专辑聚合、队列恢复、配置损坏恢复、音频欠载 | 部分（9 条） |

#### P2 — 体验与覆盖

| # | 事项 | 验收标准 | 状态 |
|---|---|---|---|
| P2-1 | Opus | 真实文件能播；先验证 symphonia feature，再决定是否动 `Cargo.toml` | 未开始 |
| P2-2 | 快捷键全集 | Enter 播放选中、Del 移出歌单、Ctrl+O 加文件夹、M 静音；README 出表 | 未开始 |
| P2-3 | 统计页 | 最近播放 + Top 20，数据已在 `cfg.plays` | 未开始 |
| P2-4 | DPI 缩放 | 150% 不错位；`layout.rs` 引入缩放系数 | 未开始 |
| P2-5 | 扫描增量入库 | 万首库合并时无单帧长卡（需先解 P1-3） | 未开始 |

### 10.3 技术债

| 项 | 说明 |
|---|---|
| 槽位仍是裸 `usize` | 删除已不需要重映射，但类型上没有 `TrackId` 保护，误把"行号/队列位置"当下标用编译器拦不住 |
| `State` 反向依赖 | → `render::cover`（GDI+ 句柄）与 `edit_set_text`（Win32 EDIT） |
| Ticker 忙轮询 | 无退出条件，空闲也每 40ms 唤醒 |
| 扫描一次性合并 | 万首库合并可能单帧偏长；无细粒度反馈（只有 n/N） |
| 歌单能力有限 | 无封面、无 m3u 导入导出、不能批量加歌 |
| 封面固定 160px | 高分屏 2x 需要重算 |
| 扫描指纹精度 | 大小 + mtime(秒)；同秒等大小替换会漏判 |
| 无 Opus / APE / WMA | symphonia 未开 opus feature；ape/wma 无纯 Rust 解码器（§10.4） |
| GDI+ 描边笔未复用 | 十余处 `GdipCreatePen1` 每次新建；等有性能证据再做 |
| 无 DPI 缩放 | 已声明 Per-Monitor V2，布局仍是 1x 像素 |
| 大文件 | `main.rs` 2279 / `state.rs` 1788 / `render/gfx.rs` 808 |

### 10.4 明确不采纳

| 提议 | 结论 | 理由 |
|---|---|---|
| 拆 domain / application / audio / library / persistence / ui / render / platform 八层目录 | 不采纳 | 1.24 万行单人项目，收益低于改动成本；责任边界已在 §2.1，用 review 守 |
| 引入 serde / serde_json | 不采纳 | 配置结构扁平；现有解析已有 BOM 兼容、默认值、损坏回退、原子写。收益≈0，代价是编译时间与包体 |
| 引入 FFmpeg（补 APE / WMA / WavPack） | 不采纳 | 只为少数格式，包体从个位数 MB 涨到 30MB+，许可与维护成本过高；WMA 若确有需求走 Media Foundation |
| 引入 rubato / 现成无锁 ring crate | 暂不采纳 | 先用零依赖方案（原子游标 + 定长环 + Catmull-Rom）；新依赖需维护者点头 |
| 自研复杂无锁结构（多生产者、可扩容） | 不采纳 | 未经验证的并发结构比一把锁更危险；只做单生产者单消费者的定长环 |
| 全仓 `cargo fmt --check` | 不采纳 | 手写对齐风格会产出全仓 diff，违反 §1-4；只要求新代码保持文件内风格 |
| 内存硬指标（峰值 < 10MB 等） | 不采纳 | 按 §2.8 管理：不设门槛，只要求归属、上限、失效 |
| 一次性大重构（同时改状态/渲染/音频/扫描） | 不采纳 | 无法定位回归；一轮一件事，每轮 `cargo check` + `cargo test` |

---

## 11. 验收清单

1. 深色 / 浅色各看一次：标题条、侧栏、表头、列表、宫格、设置页、沉浸页。
2. 列表与宫格滚到顶/底：无越界绘制、末行标题完整、表头不被压。
3. 搜索 300ms 出结果、Esc 清空、结果内双击播放与"播放全部"正常。
4. A-Z 点 K → 拼音 K 开头的歌在列；`#` 兜底正常。
5. 底栏：播放/暂停、上/下一首、模式三态、音量拖拽、队列按钮、沉浸进出。
6. 进度条：0 进度有滑块、时间两端对齐；拖动松手才跳转。
7. 滚动、hover、按下、弹层开合无残留高亮。
8. 关窗再开：窗口位置/大小、主题、视图模式、音量、播放模式、文件夹折叠、歌单、队列全部还原。
9. 歌手页 / 歌单三页 / 右键菜单 / 多选条：增删改查与返回键正常。
10. 多格式：mp3 / m4a / wav / ogg 能进库并播放；48k / 单声道不变速不变调。
11. 扫描：加 1000 首目录时窗口可拖动、进度在走；Esc 可取消；取消后重扫能跑完。
12. 重扫同步：改标签、删文件、加文件后重扫，列表与磁盘一致；删掉正在播的歌会停播。
13. 启动：有缓存时曲库立即出现并后台校准；删掉 `scan.bin` 后能完整扫出。
14. 音频：拔掉设备 / 切到蓝牙后有明确提示（P0-4 完成后）。
15. 托盘：关闭/最小化行为符合设置；媒体键可控播放。

---

## 12. 历史决策（不要推翻）

| 决策 | 原因 |
|---|---|
| 不用 egui / iced / tauri，全 GDI+ 自绘 | 视觉完全可控 |
| 搜索框用真 `EDIT` 子窗口 | 自绘收键盘在实机不可靠（IME、选区、剪贴板）；歌单改名复用同一个 EDIT |
| 配置手写 JSON，不引 serde | 结构简单，不为它增加依赖与编译时间 |
| 曲库不建数据库 | 启动读 `scan.bin` 秒填 + 后台校准，避免索引长期不同步 |
| `scan.bin` 只当缓存 | 每次启动用真实磁盘校准增删改，允许它过期 |
| `playlists` / `plays` / `queue` 存绝对路径 | 重扫后下标会错位 |
| 播放队列 = 快照，切视图不改写 | 用户播放的是"那批歌"；旧实现切视图重建队列，32 首变 241 首 |
| 洗牌只洗队列，不洗当前列表 | 洗的是"待播"，不是"屏幕" |
| 播放模式只有三态 | 与"列表循环"唯一差别是尾部停止，实际无此需求 |
| 歌单做成三个视图 | 侧栏塞歌单会溢出；添加页整行点选比拖拽可靠 |
| 歌手页是"一行一位歌手 + 详情页" | 原实现只是把全部歌曲换个标题 |
| 空串在文本原语层早退 | 一处兜住全部元数据 |
| `decode_cover` 放 `render/cover.rs` | 用了 WIC/ole32，放进零 UI 的 `flac.rs` 会破坏红线 |
| 阴影唯一出口 `render/elevate.rs` | 多层实心矩形会产生硬边台阶 |
| `shuffle_*` / `first_letter` / `norm_artist` 放 `state.rs` | 放 `app.rs` 会形成 `state ↔ app` 循环依赖 |
| 实心画刷按颜色缓存、句柄不许 Delete | 每帧几百次 Create/Delete 是最大热点 |
| 扫描结果一次性合并，不边扫边追加 | 万首库合并先保证一次性一致性；封面已按稳定专辑身份缓存 |
| 内存不设硬上限 | 体验优先；改为每 MB 有归属（§2.8） |
| 音频回调用 `try_lock` + 定长环，不引入无锁 crate | 回调"绝不等锁"即可满足实时性；自研或引入复杂无锁结构风险高于收益 |
| 删除曲目打槽位标记，不重排下标 | 重映射是所有"指错歌"bug 的源头；代价只是少量空槽（字段已清空），整库重载时自然回收 |
| 默认先给方案再写代码 | 维护者要先做取舍；明确说"直接改 / 都可以"才进代码 |

---

## 13. 与 Agent 协作的交付格式

- 中文，结论先行，能表格不段落；不解释基础概念。
- 默认先出方案（§1-7），五段：现象/根因、建议与取舍、分步实施、验收方法、风险。
- 交付 = 「文件 → 改了什么 → 为什么」表格 + 实际执行的命令与退出码 + 需人工回归的点。
- 结论只分三档：已实机 / 已过 check + test / 未验证。没跑过的不写"应该没问题"。
- 不确定就说不确定并给验证方法；不编造行号或函数名。
- 收尾自检：是否跑了不该跑的构建、改了版本号、动了无关代码、该更新的文档没更新、把"待实机"写成"完成"、加了没有上限的缓存。

---

## 14. 排查手册

> 这是 Windows 子系统程序，没有控制台，`println!` 与 panic 都看不到。要么写文件，要么用开关法。

### 14.1 闪退（`0xC000041D` / `0xC0000005`）

1. **看事件日志**：`Get-WinEvent -LogName Application -ProviderName 'Application Error'` 找错误模块与异常代码。`USER32.dll` + `0xC000041D` 几乎一定是画字传了空串（§2.4-4）或回调里 panic。
2. **区分 panic 与原生崩溃**：`install_panic_hook` 写 `%APPDATA%\RustPlayer\crash.log`；空 = 原生 AV，有内容 = panic。
3. **二分绘制**：加 `RP_NO_ROWS` 之类环境开关逐段提前 return，配合 append 日志定位。
4. **复现脚本**：`Start-Process .\target\debug\RustPlayer.exe -PassThru -RedirectStandardError e.log`，模拟操作后看 `$p.HasExited`（WER 对话框会让进程短暂存活）。

### 14.2 白屏 / 整块不画

- `GdipFlush` 是否跟上（§8-2）。
- 裁剪是否被 `GdipResetClip` 清掉（§8-3），或 `clip_push` 未配对。
- `paint_panels` 的面板矩形是否重叠（§7.2）。

### 14.3 点了没反应

- 打印 `hit_test` 返回值：是否被上层分支提前 return（模态框 / 菜单 / 队列 / 沉浸页）。
- 检查按钮 id 是否撞号（§9 末表）。
- 检查命中与绘制是否用同一个 `Layout` 方法。

### 14.4 滚动了但内容不刷新 / 残留高亮

- `HOVER_LEAVE` 清理列表是否漏了新字段（§8-7）。
- 缓存 key 是否漏了外观状态（§8-11）。
- 增量重绘是否漏画弹层（`menu` / `queue` / `ctx`）。

### 14.5 文字位置偏 / 字被裁

- 用 `text_center_y`（`DT_VCENTER`），不自己算基线（§8-5）。
- 文字不吃 GDI+ 裁剪，滚动容器要 `clip_push/pop`（§8-4）。
- 宽度先用 `text_w_cached` / `label*` 量，再 `ellipsize`。

### 14.6 扫描相关

| 症状 | 先查 |
|---|---|
| 添加文件夹后没反应也没进度 | `begin_scan` 是否被"已在扫"拦下（`State.scan` 残留）；`pending_scan` 是否有值 |
| 进度一直在但不结束 | 后台是否卡在不可读目录（深度/权限）；`Progress.cancel` 是否被误置 |
| 曲库少了歌 | `planned_removals` 的根目录判断（`under_roots`）；`scan.bin` 是否带进了过期条目 |
| 删掉的文件一直在 | `OnPaint` 是否调了 `poll_scan`；`cfg.folders` 是否还含该目录 |
| 扫描很慢 | 缓存是否失效（mtime 秒精度）；是否首次运行；是否 HDD |
