# CLAUDE.md

This file provides guidance to Claude Code (claude.ai/code) when working with code in this repository.

## 项目概览

rsenv 是 Windows 环境变量 / Path 管理桌面应用（Rust + CPUI 0.4.3，edition 2024），部分界面实现（自定义标题栏、状态栏、diff 等）参考了 Winc。仅 Windows 目标；UI 使用 CPUI 即时模式（版本锁定 `=0.4.3`），业务逻辑在 `src/core/`，Win32 调用集中在 `src/core/registry.rs`、`src/core/elevation.rs`、`src/platform.rs`。

CPUI API 以 `docs/cpui-cheatsheet.md` 为准（依据本地 cpui 0.4.3 源码整理，只列实际存在的 API、常见控件/容器用法与不存在的方法）；写 UI 前先查它，不要凭记忆猜 API。`docs/PLAN.md` 是早期规划，模块名与部分决策已过时，以源码为准。

## 常用命令

- `cargo test`：运行全部单元测试；`cargo test app::tests::renders_all_pages` 跑单个测试。
- `cargo check` / `cargo build`：debug 构建（release 才隐藏控制台，`main.rs` 用 `cfg_attr(not(debug_assertions), windows_subsystem = "windows")`）。
- 运行/热重载应用用 `run-rsenv` skill（`.claude/skills/run-rsenv/SKILL.md`）：托管 `scripts/dev.mjs`，Stop hook 检查代码指纹后自动触发重载；也可在普通终端执行 `./dev`（按 `r` 重编译重启、`q` 退出）。`cargo build` 前需注意运行中的 `rsenv.exe` 会锁住 target 文件，优先用 driver 的 reload。
- 测试隔离：app 测试必须用临时 `Store`（见 `app::tests::test_app`），不要写入真实 `%APPDATA%\rsenv\data.json`。UI 测试用 `cpui::doctest::run(app)` 离屏渲染。

## 架构要点

### 数据流与状态

- `src/main.rs`：读取 `AppData`，创建 CPUI `Options`（窗口尺寸/位置/最大化还原、字体、`Locale`、图标、快捷键），然后启动 `RsenvApp`。提权 helper 走同一 exe 的 `--elevated` 子命令（在进入 cpui 前分派）。
- `src/app/mod.rs` 的 `RsenvApp` 持有：`Store`/`AppData`（本地数据）、`Snapshot`（注册表快照）、`Tasks`（后台线程 + channel + CPUI `Waker`）、页面与各弹窗状态。
- CPUI 一帧可能运行多个 pass；`App::ui` 回调里只读状态、发信号，不直接做耗时/持久化副作用。变更通过 `Change`/后台任务提交，结果用 `Effect` 或 `TaskDone` 在 `process_tasks`/`drain_effects` 中统一处理。
- 自动刷新：每 5 秒静默重读快照；快照未变则跳过，变化时才清路径缓存、丢弃未修改的 Path 编辑、重检管理员。窗口几何变化 400ms 防抖落盘（每帧重新安排唤醒，避免被自动刷新定时器覆盖），关闭时再保存。

### 注册表与提权

- 读取经 `Snapshot::load()`；写入经 `Change` 组装系统/用户 `EnvOp`，在后台线程执行。非管理员写系统变量时通过 `ShellExecuteExW("runas")` 启动自身 `--elevated apply <临时JSON>`，一次批量操作只弹一次 UAC；取消映射为 `ApplyError::Cancelled`。写入后广播 `WM_SETTINGCHANGE("Environment")`。
- 注册表保留 `REG_SZ` / `REG_EXPAND_SZ` 类型（`RegVar.expand`）。
- Path 判定规则集中在 `core/path_var.rs`（`is_path_like`、`is_path_list_var`，PATHEXT 等排除、`%VAR%` 展开用户优先于系统）；不要在 UI 层另写判定口径。

### 持久化与备份

- `%APPDATA%\rsenv\data.json`：`Store::load/save` 原子写入；`AppData { settings, groups, alternatives, disabled, ui }`，UI 状态（面板展开、Path 变量卡片折叠、窗口位置尺寸、分页大小）也在这里；损坏文件会改名为 `.bad-<时间戳>`。语言 `language` 不在备份内，导入时保留当前语言。
- 备份 JSON 格式为 version 1.2.0：`core/backup.rs` 负责构建、导出轮转（移入回收站）、列表、清理重复、覆盖/增量导入计划。`rsenv-initial` 首次备份受保护：不参与轮转/去重清理、不计入数量。首次使用必须先完成备份（`Gate`），完成前应用只读。
- 备份对比：`config.rs::open_backup_diff` 计算路径差异与 JSON 行级 diff；`diff_view.rs` 渲染全屏双栏（当前配置/备份），未变化行默认折叠为可点击展开/收起的块，文本自动换行（列表用 `estimated_row_height` 自适应行高）。

### 界面

- 页面：环境变量 / Path 变量 / 变量组 / 配置（`Page` 枚举，路由在 `App::ui`）。结构：顶栏（导航、搜索、页面操作、自定义窗口按钮）+ 内容区 + 状态栏（非管理员徽标、统计、路径检测、卡片/表格切换、版本）。
- 无边框自定义标题栏：`Options::decorations(false)` + `top_bar` 的 `.drag_window()`，最小化/最大化/关闭调用 CPUI window API，最大化按钮带 `.maximize_button()` 以支持 Win11 Snap。主题由 `app_theme()` 覆盖 CPUI `Theme` 字段（深色 `#111114`/`#1C1C22`，浅色自定义），调用 `.with_accent(accent)`。
- 普通弹窗使用 CPUI `ui.dialog`（固定宽度 512，内容自然滚动）；备份对比因需要宽屏，用 `ui.overlay(Place::Fill)` 全屏自绘面板。上下文菜单、toast（默认右下；成功类 1.5 秒）、tooltip 见 cheatsheet。
- 图标：`build.rs` 用 embed-resource 将 `assets/logo.ico` 嵌入 exe 资源；`main.rs` 用 `assets/logo.png` 设置窗口图标（`assets/logo.*` 已跟踪，新增资源需同步 build.rs / include_bytes）。

### 多语言（Fluent）

- `src/i18n.rs`：编译时嵌入 `locales/<lang>/<domain>.ftl`，`crate::t!("id")` 或 `crate::t!("id", arg = value)` 取文案，缺省回退 `zh-CN`；当前语言全局保存，`App::ui` 每帧按 `settings.language` 调用 `set_locale`，并同步 CPUI `Locale`。
- 文件域：`common`、`app`、`home`、`groups`、`config`、`core`；消息 id 按文件域加前缀（`app-*`、`home-*` 等），同一 id 不可跨文件重复（bundle 加载会 panic）。中英文 key 与参数名必须一一对应。
- `Scope::label()` 已走全局语言；新增用户可见文案时同时补 `zh-CN`/`en-US` 两条，中文简洁凝练。

### 核心与平台模块

- `core/model.rs`：数据模型与设置宽严兼容解析；`core/env.rs`：注册表快照与 `%VAR%` 解析；`core/diff.rs`：JSON 规范化（排序键、去 exportTime）、行级 diff 与 Path diff；`core/store.rs`：本地持久化；`core/registry.rs` / `core/elevation.rs`：注册表与 UAC 提权；`platform.rs`：打开路径/URL、回收站、资源管理器定位。
- `app/logic.rs`：合并变量、搜索匹配、路径状态缓存、相对时间、删除计划；`app/ops.rs`：`Change`/`Effect`/后台 `Tasks`。
