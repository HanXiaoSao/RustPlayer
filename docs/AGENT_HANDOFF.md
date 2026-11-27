# 交接文档（新会话从这里开始）

> 给接手的 Agent：读完这一篇就能直接干活。**不要从头读源码**，先读本文 + `BACKLOG.md` 的 P0，再看具体文件。

## 0. 一句话现状

RustPlayer 是一个 Windows 本地 FLAC 播放器（Rust + Win32 + GDI+ 全自绘），0.0.1 开发中。
2026-11-27 完成了一次「5242 行单文件 → 18 个模块」的纯平移重构，**已编译通过（0 error 0 warning）**，
但重构只搬代码不改行为，实机验收暴露了 9 个交互缺陷（P0），当前轮次的任务就是把 P0 修完。

- 工作区：`C:\Users\haier\Desktop\KaiFa\JianYinYue`
- 仓库：`https://github.com/HanXiaoSao/RustPlayer`（master）
- 版本：`0.0.1`（Cargo.toml），**未经用户明确要求不要改**
- 规模：18 个源文件 / 6795 行；`main.rs` 1357 行，其余按 `docs/ARCHITECTURE.md` 的模块表

## 1. 用户铁律（违反一次就会被驳回）

1. **不要跑编译、不要跑测试、不要跑 `cargo check` / `cargo run` / `cargo build`。**
   用户自己接管终端。你的交付物是代码 + 一句话说明「请跑 cargo run」。
   静态自检可以做（读文件、grep、括号平衡、import 审计），动态验证一律交给用户。
2. **不要自作主张改版本号**（`Cargo.toml` / `Cargo.lock` 的 version，以及任何 tag）。
3. **`audio.rs` / `flac.rs` / `lyrics.rs` 必须保持零 UI、零 GDI 依赖**（纯 std / cpal / symphonia）。
   任何让它们 `use crate::ui` 或 `use winapi::um::wingdi` 的改动都是错的。这条是架构红线。
4. **不要顺手重构。** 用户会明确说「只修 A」还是「允许拆文件」。没被授权就只改与缺陷直接相关的行，
   不重排函数、不改命名、不调整格式。
5. **不要删 `.workbuddy/`**（项目记忆），不要删 `target/`（免得重编），不要动 `test_flac100/`（2.6G 测试音频）。

## 2. 30 秒上手

```
README.md                 项目是什么、怎么跑、功能清单
docs/ARCHITECTURE.md      分层、线程、绘制管线、布局、7 个关键机制、架构债
docs/BACKLOG.md           P0 九条（含定位与修法）、P1/P2/P3、验收清单
docs/AGENT_HANDOFF.md     本文
```

改代码时的最短路径：

1. 在 `BACKLOG.md` 里选中一条 P0，读它的「定位」。
2. 打开对应文件的对应行，**先只读**，确认现象能由代码解释。
3. 定点改；改完立刻静态自检（见 §6）。
4. 交付：列出「文件:行 + 改了什么 + 为什么」，末尾给用户一条要跑的命令。

## 3. 当前状态

| 项 | 状态 |
|---|---|
| 编译 | 通过（用户实测，0 error 0 warning） |
| 重构 | 完成：18 文件，纯平移，行为未变 |
| 未提交 | 重构后尚未 commit（用户自行决定提交时机，**不要代为 commit/push**，除非明确要求） |
| P0 | 9 条全部未修 |
| P1 | 未开始（组件化：scroll / list / cards + LibraryView） |

## 4. 本轮任务：修 P0（顺序很重要）

建议顺序（后面依赖前面的结论）：

1. **P0-2 裁剪被 `draw_cover` 清掉** —— 先修这个，它是 P0-1 的疑似同一根因，也是所有「画到内容区外」的源头。
2. **P0-1 表头** —— 修完 P0-2 再验，若仍重叠再改「行 → 表头」的绘制顺序与不透明底板。
3. **P0-3 宫格数据源** —— 需要同时改绘制 / 命中 / 滚动上限 / A-Z 四处，别只改绘制。
4. **P0-6 宫格高度** —— 改 `card_h` 会改变滚动上限，接着 P0-3 一起验。
5. **P0-4 返回箭头 / P0-5 胶囊溢出** —— 纯绘制，独立。
6. **P0-7 字体** —— 一处改 `font_for`，但要区分「画在模糊层上的文字」不做 ClearType。
7. **P0-8 我喜欢 / P0-9 拼音** —— 功能补口，涉及 `View` 枚举与侧栏，改动面最大，放最后。

每条修完在 `BACKLOG.md` 里把标题前的状态改掉（或加 ✅），保持文档和代码同步。

## 5. 代码地图（常用锚点）

| 想改 | 去哪 |
|---|---|
| 窗口/消息循环/搜索框子控件 | `main.rs`：`frame_proc`(~330)、`canvas_proc`(~700)、`edit_proc`(~280)、`make_frameless` |
| 布局尺寸（行高、卡片、表头、底栏） | `layout.rs:63-127`（常量）、`Layout` 的 42 个方法 |
| 命中测试顺序 | `ui/mod.rs`（协调器，**顺序即行为契约**） |
| 列表 + 表头 | `ui/content.rs:302` `draw_table`、`:394` `draw_track_list` |
| 宫格 | `ui/content.rs:240` `draw_grid` |
| 搜索页 | `ui/content.rs:605` `draw_search` |
| 设置页 | `ui/content.rs:701` `draw_settings` |
| A-Z 索引 | `ui/content.rs:523` `AZ_LETTERS`、`:554` `draw_az_rail`、`:539` `az_available`、`:585` `az_jump` |
| 排序/视图切换胶囊 | `ui/content.rs:103` `draw_library_header` |
| 底栏 | `ui/player_bar.rs`（`Chrome` 缓存静态部分） |
| 沉浸页/歌词 | `ui/immersive.rs` |
| 字体、文本、图标、圆角封面 | `render/gfx.rs`（`font_for:156`、`text:167`、`ellipsize:197`、`draw_cover:240`、11 个 `glyph_*`） |
| 整帧合成 / 脏矩形 | `render/mod.rs:126` `paint_all`、`:149` `paint_panels` |
| 状态模型 / 排序 / 队列 / 搜索 | `state.rs`（`State:117`、`refresh_order:541`、`rebuild_album_order:575`、`rebuild_albums:231`） |
| 扫描 / 播放控制 | `app.rs`（`collect_flac:68`、`add_paths:92`、`play_at:277`、`step_track:319`） |
| 配置读写 | `config.rs`（手写 JSON，无 serde） |
| 配色 | `theme.rs`（`DARK_T:97`、`LIGHT_T:121`、`th()`、`c_*` = COLORREF、`g_*`/`ga` = ARGB） |

搜索技巧：`grep -n "fn draw_" src/ui/*.rs`、`grep -n "btn ==\|h.btn =" src/ui/`（按钮 id 体系见 `state.rs:141` 注释）。

## 6. 改动方法论

- **一次只改一件事。** 用户明确反对「配色和拆分混做」，同理不要把「修裁剪」和「改布局常量」混在一份补丁里。
- **不要重排代码。** 平移重构刚做完，重新排序会让下一轮 diff 无法 review。
- **静态自检清单**（交付前自己过一遍）：
  - 新加的 `use` 是否真的存在（模块路径、`pub(crate)` 可见性）；
  - 改过的函数签名是否所有调用点都同步（grep 函数名）；
  - 括号/花括号平衡；
  - `impl Trait for X` 里的方法**不能带 `pub(crate)`**（编译过，已踩过）；
  - 跨模块调用根模块（`main.rs`）的自由函数，必须 `pub(crate)` + `use crate::xxx`。
- **交付格式**：`文件:行 → 改了什么 → 为什么` 的表格 + 「请跑 `cargo check` / `cargo run`」+ 需要人工回归的点。
  不要贴大段代码，不要写「已完成 😊」。

## 7. 常见坑（都是真踩过的）

1. **GDI+ 颜色要 ARGB**：`GdipCreatePen1` 传 `c_faint()`（COLORREF，alpha=0）会画出透明笔，屏幕上什么都没有。
   用 `g_*()` / `ga(255, th().xxx)`。
2. **裁剪不可嵌套**：`draw_cover` 内部 `GdipResetClip` 会清掉调用方的裁剪（P0-2 根因）。
   任何「我在里面设了 clip，结果外面失控」的现象先查这个。
3. **Z 序**：搜索框 `EDIT` 必须 `SetWindowPos(HWND_TOP)`，否则被 canvas 每帧盖住（「能打字看不见字」）。
   弹层（排序菜单、沉浸页）必须最后画。
4. **hover 不能直接改 state**：paint 里已经 `borrow_mut()`，用原子标志 `HOVER_LEAVE` 传递，由 paint 消费。
5. **脏矩形漏侧栏**：`side_panel.right == main_panel.left`，相交判断会认为不相交，必须显式 `redraw_side`。
6. **`static mut` 别取引用**：`Option<String>.take()` 会触发 `static_mut_refs`（Rust 2024 兼容性警告）。
   已改成 `Mutex<Option<String>>` + `edit_pending_store/take`。其他标量 static 没问题。
7. **双击要自己计时**：nwg 窗口类没有 `CS_DBLCLKS`，用 `GetDoubleClickTime()` + `now_ms()`。
8. **改 `card_h` / `row_h` / `head_h` 会连带改滚动上限和命中区**，三处（绘制、`grid_content_h`、`hit_rows`）都要看。

## 8. 构建与验证（由用户执行）

```bash
cargo check                 # 快
cargo run --release         # 用配置里的文件夹
cargo run --release -- "D:\Music\某目录"   # 追加曲库目录（会写回 config）
```

配置在 `%APPDATA%\RustPlayer\config.json`；测试时想从零开始就直接删这个文件（会走默认值，曲库为空）。
人工验收清单在 `docs/BACKLOG.md` 末尾（10 条），每次交付都建议提醒用户过一遍。

## 9. 历史决策（别推翻，除非用户要求）

| 决策 | 原因 |
|---|---|
| 不用 egui/iced/tauri，全 GDI+ 自绘 | 用户要的就是「自己画」，视觉完全可控 |
| 搜索框用真 `EDIT` 子窗口 | 自绘收键盘在实机不可靠：IME、选区、剪贴板全要自己实现 |
| 配置用手写 JSON，不引 serde | 结构简单（bool/number/嵌套 rect/字符串数组），不想为它增加依赖与编译时间 |
| 曲库不建数据库 | 曲目来自 `config.folders` + argv，每次启动重扫，7G/240 首 <1s，避免索引不同步 |
| `liked` 存绝对路径而非下标 | 重扫后下标会错位，路径是稳定 id |
| 洗牌只在切模式时重建 | 每点一次重洗会让「上一首」失效 |
| `decode_cover` 放 `render/cover.rs` | 用了 GDI+/ole32，放进 `flac.rs` 会破坏「纯 std」红线 |
| `shuffle_*` / `first_letter` 放 `state.rs` | 被 `impl State` 调用，放 `app.rs` 会形成 `state ↔ app` 循环依赖 |

## 10. 沟通风格

- 中文，**结论先行**，能用表格就不用段落。
- 用户是开发者，懂 Rust 与 Win32，不需要解释什么是 `Box`。
- 不确定就说不确定，并给出「怎么验证」。**不要编造行号或函数名**——用户会立刻发现。
- 被驳回时先接受，别辩解；用户的判断优先。
- 交付前自查一遍「我是不是又跑了构建 / 改了版本号 / 动了无关代码」。

## 11. 新会话开场模板（可直接粘贴给下一个 Agent）

> 这是一个 Windows 本地 FLAC 播放器（Rust + Win32 + GDI+ 自绘），工作区
> `C:\Users\haier\Desktop\KaiFa\JianYinYue`。先读 `docs/AGENT_HANDOFF.md`，
> 再读 `docs/BACKLOG.md` 的 P0 清单。铁律：不要跑任何 cargo 命令（我自己编译），
> 不要改版本号，`audio.rs`/`flac.rs`/`lyrics.rs` 不许引入 UI/GDI 依赖。
> 本轮任务：修 P0-2（`draw_cover` 清掉外层裁剪）和 P0-1（表头被行压住），只改这两处。
