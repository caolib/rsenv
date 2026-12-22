# rsenv

[English](../README.md)

使用 Rust 和 [CPUI](https://crates.io/crates/cpui)（锁定 `0.4.3`）编写的 Windows 环境变量与 Path 管理桌面应用。

## 功能

- **环境变量**：系统/用户作用域分页展示；卡片与表格布局；搜索；敏感值遮挡；备用值及备注；右键菜单支持复制 Key、Value、`KEY=VALUE`，打开路径/URL，编辑与删除。
- **Path 变量**：独立页面逐条编辑、插入、删除、检测重复与缺失路径、保存前差异确认；卡片折叠状态持久化。
- **变量组**：将相关变量保存为变量组；支持方案的创建、复制、应用与切换，系统作用域批量提权一次。
- **配置**：简体中文/英文切换、主题（跟随系统/浅色/深色）、主题色、字体、敏感关键词、默认导出目录、备份保留数量及备份管理。
- **备份**：首次使用备份门禁（完成前只读）；变更后自动备份；JSON 备份格式 version 1.2.0；覆盖/增量导入；清理重复；单项与批量删除（移入回收站）；全屏双栏 diff 查看，未变化区默认折叠可展开，Path 差异逐项展示。
- **桌面集成**：自定义无边框标题栏、窗口位置尺寸与最大化状态恢复、应用图标、每 5 秒静默刷新注册表变更、按需 UAC 提权。

## 环境要求

- Windows 10/11
- Rust 1.89+（MSVC 工具链）及 Windows SDK（嵌入图标需要 `rc.exe`）

## 构建与运行

```bash
cargo build --release
cargo test
```

开发时运行 `./dev`（Git Bash）或 `dev.cmd`（Windows 终端），按 `r` 重新编译并重启应用，按 `q` 退出；开发运行器需要 Node.js 18+。

## 数据与备份

- 本地设置与界面状态：`%APPDATA%\rsenv\data.json`
- 默认备份目录：`文档\rsenv-backups`（可在配置页修改）
- 备份为 version 1.2.0 JSON 文件，轮转或删除时移入回收站
- 首次备份 `rsenv-initial-*.json` 受保护，不参与轮转与自动清理

## 项目结构

```
src/
  main.rs        入口、窗口选项、图标与语言初始化
  i18n.rs        Fluent 本地化加载与 `t!` 宏
  app/           即时模式界面、状态、后台任务与差异视图
  core/          领域逻辑：模型、持久化、注册表、提权、备份、diff、Path 规则、快照
  platform.rs    Win32 辅助（打开路径/URL、回收站、资源管理器）
locales/         Fluent 文案（zh-CN、en-US）
assets/          应用图标（ICO 嵌入可执行文件，PNG 用作窗口图标）
docs/            API 速查、规划文档、中文 README
```

文案位于 `locales/zh-CN/*.ftl` 与 `locales/en-US/*.ftl`，按领域分文件（`common`、`app`、`home`、`groups`、`config`、`core`）；新增文案时需同时补齐中英文的消息 id 与参数。

部分界面交互（自定义标题栏、状态栏、diff 样式）参考了 Winc。
