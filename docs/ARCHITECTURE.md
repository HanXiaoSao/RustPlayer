# 架构

本文只写“代码为什么长这样”，逐条对应源码位置。改代码前请先读 `AGENT_HANDOFF.md` 的铁律。

## 1. 分层与依赖方向

```
                  ┌──────────── main.rs ────────────┐
                  │ 窗口注册 / WndProc / 消息循环    │
                  └───────┬──────────────┬──────────┘
             ┌────────────▼───┐   ┌──────▼─────────┐
             │      ui/       │   │    render/     │
             │ 命中测试 + 绘制 │   │ 合成 / GDI+ /  │
             │  （只读 state） │   │ 封面线程        │
             └────────┬───────┘   └──────┬─────────┘
                      │                  │
             ┌────────▼──────────────────▼─────────┐
             │  state.rs（数据 + 视图 + 队列 + 缓存）│
             │  layout.rs（矩形）  theme.rs（配色）  │
             └────────┬───────────────────┬────────┘
                      │                   │
             ┌────────▼──────┐   ┌────────▼────────┐
             │    app.rs     │   │  config.rs      │
             │ 动作 / 扫描    │   │  持久化         │
             └────────┬──────┘   └─────────────────┘
                      │
        ┌─────────────▼──────────────┬──────────────┐
        │  flac.rs   lyrics.rs       │  audio.rs    │
        │  （纯 std，零 UI/GDI）      │（cpal+symphonia）│
        └────────────────────────────┴──────────────┘
```

依赖是单向的：底层三个模块（`flac` / `lyrics` / `audio`）**不认识**上面任何东西，可以被单独复用或移植。
这条边界是硬约束，Review 时第一件事就是看有没有被破坏。

## 2. 模块表

| 文件 | 行数 | 职责 | 允许依赖 |
|---|---:|---|---|
| `main.rs` | 1357 | 入口、GDI+ 启停、无边框窗口、`frame_proc` / `canvas_proc` / `edit_proc`、搜索框子控件、全局静态 | 全部 |
| `app.rs` | 365 | 扫描、加/删文件夹、播放控制、`want_set`（该请求哪些封面） | state / audio / flac / config |
| `state.rs` | 751 | `State`、`View`/`Mode`/`SortKey`/`PlayMode`、排序、专辑聚合、洗牌队列、搜索、封面缓存 | flac / config / layout |
| `layout.rs` | 333 | 42 个矩形方法 + 常量（`TITLE_H`、行高、卡片尺寸…） | 仅 `state::View` |
| `theme.rs` | 217 | `DARK_T` / `LIGHT_T`、`th()`、`rgb`/`ga`/`hov` 颜色助手 | 无 |
| `config.rs` | 435 | 手写 JSON 读写，原子写入 | 无 |
| `flac.rs` | 123 | `Track` + `scan_flac`（STREAMINFO / VORBIS_COMMENT / PICTURE 位置） | **仅 std** |
| `lyrics.rs` | 107 | LRC 解析 | **仅 std** |
| `audio.rs` | 188 | 解码线程 → 环形缓冲 → cpal 回调 | **仅 cpal / symphonia** |
| `render/mod.rs` | 208 | `paint_all`（整帧）/ `paint_panels`（脏矩形）、`BackBuffer` | state / 全部 ui |
| `render/gfx.rs` | 451 | GDI+ 外部函数声明、字体缓存、`text`/`ellipsize`、11 个矢量图标、`draw_cover` | theme |
| `render/cover.rs` | 221 | 封面解码线程、`CoverJob`/`CoverDone`、圆角预遮罩 | flac / gfx |
| `ui/mod.rs` | 103 | `Hit` 结构 + `hit_test` 协调器（顺序敏感） | 各 ui 段 |
| `ui/top_bar.rs` | 236 | 标题条、搜索胶囊、主题/沉浸/窗口按钮 | state / gfx |
| `ui/sidebar.rs` | 213 | 导航、文件夹列表（折叠/筛选）、设置入口 | state / gfx |
| `ui/content.rs` | 914 | 表头、列表、宫格、搜索页、设置页、A-Z、滚动条、定位按钮 | state / gfx |
| `ui/player_bar.rs` | 262 | 底栏：静态部分缓存进 `Chrome`，进度行每帧画 | state / gfx |
| `ui/immersive.rs` | 311 | 沉浸页：1/4 分辨率封面三次箱式模糊 + 歌词阻尼滚动 | state / gfx |

## 3. 线程模型

| 线程 | 拥有 | 通信 |
|---|---|---|
| UI 线程 | `Rc<RefCell<State>>`、所有 GDI/GDI+ 句柄 | 收 `CoverDone`、读 `Audio.shared` |
| 封面线程 | `Image` 解码（GDI+/ole32） | `Sender<CoverJob>` → `Receiver<CoverDone>` |
| 音频线程 | symphonia 解码器、环形缓冲 | `Arc<Shared>`：`playing` / `volume` / `seek` 原子量 + `Condvar` |

- `State` 不是 `Send`（含 `Rc`），只在 UI 线程碰；封面线程只拿路径，回传像素。
- 封面的创建与释放只有一个入口：`State::sync_covers`（每帧调用）。离开视口的封面会被 `dispose_all`/单卡释放，
  这样长时间滚动不会泄漏 GDI+ 位图。
- `Audio` 的播放进度由 UI 每帧轮询原子量，不靠回调推 UI（避免跨线程 `borrow_mut` 打架）。

## 4. 绘制管线

**整帧**：`paint_all(g, hdc, bb, …)`

```
fill_rect_gdi(bb, 页面色)
  ├─ draw_titlebar    （标题条：logo、搜索胶囊、窗口按钮）
  ├─ draw_sidebar
  ├─ draw_main        （按 view / mode 分派：settings | grid | track_list）
  ├─ chrome.ensure()  → 底栏静态部分画进独立位图，BitBlt 上来
  ├─ draw_bar_live    （进度、时间、音量）
  └─ draw_menu        （排序下拉，必须在最上层）
```

**局部**：`paint_panels(…, dirty)` 按四个面板（标题条 / 侧栏 / 主区 / 底栏）判断是否与脏矩形相交，
只重画相交的面板，返回实际重绘的区域用于 `BitBlt`。

要点：

- `BackBuffer` 是唯一画布，所有绘制都在它的 HDC 上完成，最后一次性贴到窗口，**没有逐图元闪屏**。
- 底栏静态部分（封面、歌名、按钮）缓存在 `Chrome` 位图里，`key` 变了才重画；进度条那行每帧手绘。
- 沉浸页背景缓存在 `ImmBg`，`key = (w, h, cover_id)`，切歌才重算模糊。
- 绘制顺序 = Z 序。弹层（排序菜单、搜索页、沉浸页）必须最后画。

## 5. 布局与命中测试

- `Layout::new(w, h)` 一次算完全部锚点：`TITLE_H = 44`、侧栏 200、卡片 160×206、行高 54、表头 86、底栏 84。
- **绘制与命中测试必须用同一个 `Layout` 和同一份状态**。历史上“按钮画在这里、点击判定在那里”是最高频的错，
  现在所有矩形都从 `Layout` 取，禁止在绘制函数里写魔法数字（图标内部尺寸除外）。
- `hit_test` 在 `ui/mod.rs` 里按固定顺序依次调用各段，段函数返回 `bool` 表示“已处理，停止向下”。
  这个顺序是行为契约：标题条 → 底栏封面 → 侧栏 → 底栏传输 → 主区工具条 → 模式/搜索/设置/A-Z → 定位/行。
  改动顺序会导致“点 A 触发 B”。

## 6. 数据模型要点

- `State.tracks` 是唯一真源；`order`（当前视图的 track 下标）与 `album_order`（宫格的 album 下标）都是派生缓存，
  在 `refresh_order` / `rebuild_album_order` 里重建。**任何影响筛选/排序/搜索的操作都必须调其中一个。**
- `Album` 由 `rebuild_albums` 从 tracks 聚合，`norm_album` 做归一化（去空格、小写、全角括号）合并同名专辑。
- 播放队列：`PlayMode::Sequential` 直接走 `order`；`Shuffle` 走 `shuffle: Vec<usize>` + `shuffle_pos`，
  切模式时用当前曲置顶重建，**不是每次点击都重洗**。
- `liked` 存绝对路径（比下标稳定，重扫不会错位）。
- `folder_filter` 只作用于本地音乐；进 `AllSongs` / `Recent` 时清空，进专辑页时保留以便返回。

## 7. 关键机制（都是踩过坑才长成这样的）

1. **无边框窗口的白边**：必须「先挂 wndproc → 再改样式 → 再 `FRAMECHANGED`」，顺序反了系统会用边框色刷 8px 带子。
   另需 `WM_NCCALCSIZE` 取显示器工作区、`WM_NCACTIVATE` 返回 1、`WM_NCPAINT` 返回 0、
   `GCLP_HBRBACKGROUND = 0`、Win11 用 `DwmSetWindowAttribute(34)` 把 1px 边框刷成页面色。
2. **搜索框是真正的 Win32 `EDIT` 子窗口**（不是自绘）。自绘收键盘在实机不可靠（输入法、选区、剪贴板）。
   `EDIT` 必须是 `HWND_TOP`——canvas 是覆盖整个客户区的兄弟窗口，晚创建的会排到下面，导致“能打字看不见字”。
   frame 要 `WS_CLIPCHILDREN`，canvas 要 `WS_CLIPSIBLINGS`。
3. **hover 清理**：nwg 1.0.13 没有 `OnMouseLeave`。每次 `WM_MOUSEMOVE` 重新 `TrackMouseEvent(TME_LEAVE)`，
   `WM_MOUSELEAVE` / 失焦 / 最小化只置 `HOVER_LEAVE` 原子标志，由 paint 消费——直接改 state 会和 paint 的 `borrow_mut` 撞车。
4. **脏矩形与侧栏**：`side_panel.right == main_panel.left`，`touched()` 用 `r.right <= dirty.left` 判不相交，
   所以侧栏的折叠/导航永远“脏”不到自己，必须显式 `InvalidateRect(side_panel)`（`redraw_side`）。
5. **双击**：nwg 窗口类没有 `CS_DBLCLKS`，手动用 `GetDoubleClickTime()` + `now_ms()` 计时。单击只选中，双击才播放。
6. **GDI vs GDI+ 颜色**：GDI 画笔/画刷要 `COLORREF`（`c_*()`，alpha 恒为 0）；
   GDI+ 要 ARGB（`g_*()` / `ga()`）。拿 `c_faint()` 去 `GdipCreatePen1` 会画不出来——这是最隐蔽的一类“代码没错但屏幕没东西”。

## 8. 已知架构债（不要顺手改，见 BACKLOG）

- **裁剪不可嵌套**：`gfx::draw_cover` 内部 `GdipSetClipPath` 后直接 `GdipResetClip`，
  会把调用方（`draw_grid` / `draw_table`）设置的视口裁剪一起清掉。需要 `GdipSaveGraphics` / `GdipRestoreGraphics`。
  这是“宫格滚到标题栏上”“行压住表头”的直接原因。
- **字体只有一个面**：`font_for` 固定 `"Segoe UI"` + `ANTIALIASED_QUALITY`，中文靠 GDI 字体链接回退，浅色下发虚。
- **宫格数据源写死**：`draw_grid` 固定遍历 `album_order`，与“本地音乐快格应显示歌曲”的正确语义冲突。
- **没有虚拟化的抽象**：列表已按可见行裁剪绘制，但滚动/裁剪/表头吸顶仍是各函数里的手写坐标，缺 `viewport/scroll/list` 三件套。
- **Cargo features 冗余**：`winapi` 仍开着 `d2d1` / `dwrite` / `dxgiformat` / `dcommon`（Direct2D 时代的遗留），可以裁掉。
