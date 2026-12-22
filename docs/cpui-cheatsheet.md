# cpui 0.4.3 API 速查

依据本地源码 `cpui-0.4.3/src`（及 `cpui-icons-0.4.3`、`cpui-render-0.4.3`）整理，只列源码中存在的 API；签名省略了多数生命周期。

约定：
- `Element<W>` 指 `Element<'_, 'a, W>`。Element 在语句结束（Drop）时放置；读取 `.clicked()`/`.response()` 等结果也会放置。
- `Len` = `impl Length`（`f32/f64/i32/u32/usize`）。`Sz` = `impl Into<Sizing>`：数字即固定值，另有 `Sizing::FILL`、`Sizing::Grow(w)`、`Sizing::Percent(0.5)`、`Sizing::Fit`。
- `Disp` = `impl Display`（`&str`、`&String`、`format_args!(..)`、数字均可）。

## 1. App、run、重绘、后台线程

```rust
pub trait App: 'static {
    fn ui(&mut self, ui: &mut Ui<'_>);                                   // 唯一必需
    fn paint(&mut self, tag: u32, frame: &mut Frame<'_>, rect: Rect) {}  // 配合 ui.custom_area 直接绘制，可能一帧多次
    fn close_requested(&mut self, window: Window) -> bool { true }       // 返回 false 阻止关闭
    fn update(&mut self, app: &mut AppControl<'_>) {                     // 启动时、Waker 唤醒时、窗口关闭后运行
        if app.windows().is_empty() { app.quit(); }                      // 默认实现；重写时要保留这句
    }
}
pub fn run(options: Options, app: impl App) -> Result<(), cpui::Error>;
pub fn run_in_background(options: Options, app: impl App) -> Result<(), cpui::Error>; // 无初始窗口（托盘类）
```
- 不存在：`setup`、`on_close`、`on_exit`。初始化放构造函数；关闭确认用 `close_requested` + `alert_dialog`（§9）。
- `AppControl`：`windows()`、`is_window_visible(w)`、`is_window_minimized(w)`、`open_window(w, Options)`、`close_window(w)`、`request_close(w)`、`hide_window/show_window/focus_window/minimize_window(w)`、`quit()`、`waker()`。

```rust
ui.request_repaint();                             // 之后按刷新率持续重绘（动画用）
ui.request_repaint_after(Duration::from_secs(1)); // delay 后画一帧（同帧多次请求取最早）
let waker: cpui::Waker = ui.waker();              // Clone + Send + Sync；AppControl::waker() 相同
waker.wake();                                     // 任意线程：先运行 App::update，再重绘所有打开的窗口
ui.quit();   ui.elapsed() -> Duration;
```

后台任务完成后唤醒 UI（mpsc + Waker）：
```rust
// 字段：rx: Option<std::sync::mpsc::Receiver<Result<Vec<Var>, String>>>
if ui.button("刷新").icon(IconName::Refresh).loading(self.rx.is_some()).clicked() {
    let (tx, rx) = std::sync::mpsc::channel();
    let waker = ui.waker();
    std::thread::spawn(move || { let _ = tx.send(load_vars()); waker.wake(); });
    self.rx = Some(rx);
}
// ui() 开头（或 update() 中）收取结果
if let Some(Ok(result)) = self.rx.as_ref().map(|rx| rx.try_recv()) {
    self.rx = None; /* 应用 result */
}
```
注意：Windows 上最小化的窗口不运行 `ui`；最小化时也要处理结果就在 `update` 里 `try_recv`。

## 2. 布局容器与样式

构造器（都返回 `Container`，`ui` 本身没有 `p/gap` 之类方法）：
```rust
ui.row()          // 横向，子项垂直居中
ui.column()       // 纵向，子项左对齐
ui.stack()        // 叠放      ui.flow()  // 横向自动换行
ui.grid_cols(n)   // n 等列网格；ui.grid(col_min) 按最小列宽自动列数
ui.scroll()       // 纵向滚动；.flex_row() 改横向。滚动轴方向的尺寸必须 fill 或固定
ui.card()         // w_fill 的 column，带内边距、surface 背景、边框、大圆角、阴影
ui.container(Style::row())  ui.skeleton()  ui.overlay(Place::Center)  ui.overlay_for(&resp, Place::Below(resp.rect()))
```
`children` 签名与用法：
```rust
pub fn children<R>(self, f: impl FnOnce(&mut Ui<'a>) -> R) -> R;
pub fn children_with_response<R>(self, f: impl FnOnce(&mut Ui<'a>) -> R) -> (R, Response);
ui.row().gap(8).p(12).children(|ui| { ui.text("A"); ui.text("B"); });
```
不调用 `children` 的容器在 Drop 时作为空容器放置。

样式方法（Container 均可用）：
- 尺寸：`w(Sz) h(Sz) size(w,h) w_fill() h_fill() fill() min_w max_w min_h max_h aspect_ratio layout_priority col_span`
- 间距：`p px py pt pr pb pl padding(Edges::all(n)/Edges::xy(x,y)) gap gap_x gap_y m mx my mt mr mb ml margin`
- 对齐：`justify_start/center/end/between/around/evenly`、`items_start/center/end/stretch/baseline`、`center()`、`self_start/center/end/stretch`、`justify_self_*`
- 方向与定位：`flex_row flex_col flex_wrap absolute top right bottom left inset inset_x inset_y offset`
- 外观：`bg(Color) bg_gradient bg_muted bg_surface rounded(Len) rounded_sm/md/lg/full rounded_t/r/b/l/tl/tr/br/bl border(Len, Color) bordered border_dashed/dotted/solid shadow(blur, offset, color) shadow_sm/md/lg box_shadow ring opacity overflow_hidden`
- 文字继承：`text_color muted text_sm text_size tabular_nums font_weight font_thin…font_black italic not_italic mono font(FontKind) line_height`
- 其他：`style(Style) disabled(bool) drag_window scale translate col_weights row_weights when(cond, |c| c) when_some(opt, |c, v| c) hover/active/focus_within(|s: Style| s)`
- 滚动：`stick_to_end both_axes scrollbar(Scrollbar::{Hover,Scroll,Auto,Never}) scrollbar_gutter snap_start/center/end`

内容最大宽度并居中（布局按 min/max 约束尺寸，所以 `w_fill().max_w()` 有效）：
```rust
ui.scroll().fill().items_center().p(24).children(|ui| {
    ui.column().w_fill().max_w(960).gap(12).children(|ui| { /* 页面 */ });
});
```
子项右对齐：
```rust
ui.row().w_fill().children(|ui| { ui.heading("变量"); ui.spacer(); ui.button("新建"); }); // spacer 吃掉剩余空间
ui.row().w_fill().justify_end().gap(8).children(|ui| { ui.button("取消"); ui.button("保存").primary(); });
ui.button("保存").self_end();   // 在 column 中单个子项靠右
```
其他：`ui.spacer()`、`ui.separator()`（满宽 1px，`theme.border` 色）、`ui.vertical_separator()`、`ui.line_break()`（flow 中换行）、`ui.available_width() -> f32`。

`ui.key`：给循环中的子树一个稳定身份（防止列表增删时局部状态、焦点、动画错位）：
```rust
pub fn key<R>(&mut self, key: impl Hash, f: impl FnOnce(&mut Ui<'a>) -> R) -> R;
for v in &self.vars { ui.key(&v.name, |ui| { ui.text(&v.name); }); }
```
局部状态：`ui.local(key, || init) -> T`（T: Clone）、`ui.local_mut(key, || init, |v: &mut T| -> R) -> R`。

不存在：`ui.divider()`（`IconName::Divider` 只是图标）、Container 的 `.align()`（用 `items_*`/`justify_*`）。

## 3. 文本

```rust
pub fn text(&mut self, text: impl Display) -> Element<Text>;
pub fn heading(&mut self, text: impl Display) -> Element<Text>;  // 粗体，theme.font_size_heading
pub fn title(&mut self, text: impl Display) -> Element<Text>;    // 粗体，theme.font_size_title
ui.text(format_args!("{} 个变量", n)).muted().text_sm();
ui.text(&v.value).mono().selectable().truncate().w_fill();
```
`Element<Text>` 方法：`text_size(Len) text_sm line_height letter_spacing text_color(Color) muted font_weight(FontWeight) font_thin/extralight/light/normal/medium/semibold/bold/extrabold/black italic not_italic mono font(FontKind) tabular_nums(bool) text_align(Align) selectable truncate line_clamp(u32) w(Sz) w_fill`。
`FontWeight(u16)` 常量：`NORMAL=400`、`SEMIBOLD=600`、`BOLD=700` 等。`FontKind::{Ui, Mono, Math, Custom(u8)}`。Text 上不存在 underline/bg，需要时用 rich_text。

富文本（行内样式、链接、子串高亮）：
```rust
pub fn rich_text<K>(&mut self, build: impl FnOnce(&mut RichTextUi<'_, 'a, K>)) -> Element<RichText<K>>;
ui.rich_text::<()>(|t| { t.text("路径 "); t.code("C:\\bin"); t.bold("已存在"); });
if let Some(i) = ui.rich_text(|t| { t.text("见"); t.link("文档", 1usize); }).clicked_key() { /* 1 */ }
```
- `RichTextUi`：`text/bold/italic/code(t) -> TextRun`、`link(t, key: K)`、`tag(t, key: K)`。
- `TextRun`：`font_weight font_bold italic not_italic mono text_color muted underline line_through bg(Color) tabular_nums(bool)`。
- `Element<RichText<K>>`：`text_size text_sm line_height tabular_nums text_color muted text_align selectable truncate line_clamp w w_fill`，结果用 `clicked_key() middle_clicked_key() -> Option<K>`、`key_with_response() -> (Option<K>, Response)`。
- 没有链接时也要写出 K：`ui.rich_text::<()>(..)`。

子串高亮（只读文本）：
```rust
let hl = ui.theme().warning.alpha(0.35);
ui.rich_text::<()>(|t| {
    let (s, q) = (&self.value, &self.query);
    let mut last = 0;
    if !q.is_empty() { for (at, m) in s.match_indices(q.as_str()) { t.text(&s[last..at]); t.text(m).bg(hl); last = at + m.len(); } }
    t.text(&s[last..]);
}).selectable();   // Element<RichText> 没有 mono()，等宽要在每个 TextRun 上 .mono()
```
可编辑输入框的高亮用 `TextInput::highlight`（§6）。

## 4. 按钮与图标

```rust
pub fn button(&mut self, text: impl Display) -> Element<Button>;
if ui.button("保存").primary().icon(IconName::Save).clicked() { .. }
ui.button("").icon(IconName::Trash).icon_only().ghost().small().tooltip("删除");
```
- 变体：`ButtonVariant::{Primary, Secondary(默认), Outline, Ghost, Danger, Link}`；快捷方法 `primary() outline() ghost() danger() link()`，或 `variant(ButtonVariant::Danger)`。
- 选项：`small() large() w(Sz) w_fill() icon(impl Into<IconSource>) icon_end(..) icon_only() loading(bool) focusable_when_disabled(bool) action(A)`；禁用用 Element 通用的 `disabled(bool)`。
- `icon_only()` 在 debug 构建中会检查是否设置了 `tooltip`。
- 开关按钮：`ui.toggle(&mut self.on, "显示隐藏项")`，带 `outline small large icon icon_only`。
- 单独图标：`ui.icon(IconName::Warning).size(16).text_color(t.warning);`
- `IconSource` 可由 `IconName` 或 `&Bitmap` 转换得到。

`IconName` 中实际存在的名字（`#[non_exhaustive]`）：

| 含义 | 名字 |
|---|---|
| 刷新 | `Refresh` `Sync` `RotateCcw` |
| 搜索/新增/删除/编辑 | `Search` `Plus` `PlusCircle` `Trash` `Minus` `MinusCircle` `Edit` |
| 复制/剪贴板 | `Copy` `Clipboard` `ClipboardCheck` |
| 文件夹/打开 | `Folder` `FolderOpen` `FolderPlus` `Folders` `ExternalLink` `FileOpen` `Link` |
| 成功/关闭/错误 | `Check` `Success` `SquareCheck` `Checklist` `Close` `Error` |
| 设置 | `Settings`（滑杆） `Gear` |
| 显示/隐藏 | `Eye` `EyeOff` |
| 导入/导出 | `Download` `DownloadLine` `Upload` `UploadLine`（不存在 `Import`/`Export`） |
| 警告/提示 | `Warning`（三角） `Alert`（圆） `Info` `Help` |
| 管理员/权限 | `Shield` `ShieldCheck` `Lock` `User` `UserCheck`（不存在 `Admin`） |
| 列表/网格/表格 | `List` `ListOrdered` `ListTree` `Modules`（四宫格） `Card` `Table`（不存在 `Grid`） |
| 撤销/回滚 | `Undo` `Redo` `Rollback` `History` |
| 对比/差异 | `Compare` `FileDiff` `GitCompare` |
| 更多/菜单 | `More`（三点） `Menu`（汉堡） |
| 其他 | `Save` `Filter` `Sort` `Pin` `Terminal` `KeyValue` `Key` `Home` `Details` `Expand` `Shrink` `CollapseAll` `ExpandAll` `ChevronDown/Up/Left/Right` |

## 5. Element 通用修饰与 Response

`Element<W>` 通用方法（链式，返回 Self）：
- `with(|w: &mut W| ..)`、`disabled(bool)`、`tab_stop(bool)`、`maximize_button()`、`tooltip(Disp)`
- 无障碍：`aria_label aria_description aria_role aria_value aria_range`
- 布局：`self_start/center/end/stretch layout_priority col_span offset justify_self_start/center/end`
- 外边距与定位：`m mx my mt mr mb ml absolute top right bottom left inset inset_x inset_y`
- 条件：`when(bool, |e| e)`、`when_some(Option<T>, |e, v| e)`

消费 Element 并放置的结果方法：
```rust
pub fn response(self) -> Response;
pub fn clicked(self) -> bool;  // 另有 clicks()->u32 double_clicked secondary_clicked middle_clicked hovered lost_focus released changed submitted
let resp = ui.text_input(&mut self.q).placeholder("搜索").response();
```
Element 上不存在 `pressed`/`focused`，需要时先取 `.response()`。

`Response`（Copy）：`id() rect() focused() focus_ring() hovered() lost_focus() released() pressed() clicked() clicks() double_clicked() secondary_clicked() middle_clicked() changed() submitted() pasted() closed() mark_changed(&mut self)`。
- `submitted()`：单行输入框按下 Enter。
- `closed()`：badge/alert 的关闭按钮被点击。
- 自定义组件：`impl Widget for X { fn show(self, ui: &mut Ui<'_>) -> Response }`，再用 `ui.add(x)` 得到 `Element<X>`。

常用的 Ui 辅助方法：`ui.focus(&resp)`、`ui.clear_focus()`、`ui.scroll_into_view(&resp)`、`ui.tooltip(&resp, "文字")`、`ui.set_cursor(CursorIcon::..)`、`ui.key_pressed(Key::Escape)`。

## 6. 输入控件

文本输入：
```rust
pub fn text_input(&mut self, value: &mut String) -> Element<TextInput>; // 默认 w_fill
pub fn textarea(&mut self, value: &mut String) -> Element<TextInput>;   // 等价于 text_input(..).multiline(3)
if ui.text_input(&mut self.name).placeholder("变量名").clearable().submitted() { .. }
ui.textarea(&mut self.value).mono().max_rows(12);
```
- TextInput 方法：`placeholder w w_fill h h_fill small large multiline(rows) max_rows mono no_wrap autofocus unframed password revealable read_only max_length icon icon_end clearable highlight(range: Range<usize>, color: Color)`。
- `highlight` 的 range 是字节区间，每段调用一次：
```rust
let hl = ui.theme().warning.alpha(0.3);
let ranges: Vec<_> = if self.q.is_empty() { Vec::new() } else { self.value.match_indices(self.q.as_str()).map(|(i, s)| i..i + s.len()).collect() };
let mut input = ui.textarea(&mut self.value).mono();
for r in ranges { input = input.highlight(r, hl); }
```
- 程序化编辑：`ui.text_selection(&resp) -> Option<TextSelection { caret, anchor, caret_rect }>`、`ui.replace_text(&resp, range, "x")`、`ui.select_text(&resp, range)`。

下拉选择：
```rust
pub fn select<V: PartialEq + Clone, T: Display>(&mut self, value: &mut V, options: &[(V, T)]) -> Element<Select<V, T>>;
ui.select(&mut self.scope, &[(Scope::User, "用户"), (Scope::System, "系统")]).w(160);
```
方法：`disabled_options(&[V]) w small large w_fill`；`.changed()` 表示用户改了选项。

组合框（输入即过滤，值必须是选项之一）：
```rust
pub fn combobox<V: PartialEq + Clone, T: Display>(&mut self, value: &mut V, options: &[(V, T)]) -> Element<Combobox<V, T>>;
pub fn multi_combobox<V, T>(&mut self, values: &mut Vec<V>, options: &[(V, T)]) -> Element<Combobox<V, T>>;
ui.combobox(&mut self.pick, &opts).placeholder("选择变量").creatable(&mut self.created); // created 收到新输入的文本
```
方法：`creatable(&mut Option<String>) disabled_options placeholder w w_fill small large`。
不存在：自由文本加自动补全的专用控件。替代做法是 `text_input` 加 `ui.popover(&resp)` 或 `ui.overlay_for(&resp, Place::Below(resp.rect()))` 自己列候选项。

开关、勾选、单选：
```rust
ui.switch(&mut self.dark, "深色模式");                 // 另有 min_w min_h
ui.checkbox(&mut self.all, "全选").indeterminate(some);
ui.radio(&mut self.scope, Scope::User, "用户");        // radio<V: PartialEq>(&mut V, V, text)
ui.radio_group(&mut self.scope).horizontal().children(|g| { g.item(Scope::User, "用户"); g.item(Scope::System, "系统"); }); // -> bool
```

数字与颜色：
```rust
pub fn number_input<N: Num>(&mut self, value: &mut N, range: RangeInclusive<N>) -> Element<NumberInput<N>>; // Num: i8..usize, f32, f64
ui.number_input(&mut self.keep, 1..=100).step(1).w(120);
ui.slider(&mut self.zoom, 0.5..=3.0).step(0.1);
ui.color_picker(&mut self.accent).presets(&[Color::hex(0x2563eb)]);
```
- number_input 方法：`step decimals steppers_start/end/around no_steppers small large w w_fill`。另有 `range_slider`。
- color_picker 方法：`alpha() presets(&[Color])`。

徽标：
```rust
ui.badge("PATH").tone(Tone::Accent);  ui.badge("已修改").warning();
if ui.badge(tag).closable().closed() { .. }
```
`Tone::{Neutral(默认), Accent, Success, Warning, Danger}`，快捷方法 `primary() success() warning() danger()`。不存在 Info tone。

标签页与分段：
```rust
ui.tabs(&mut self.tab, &[(Tab::User, "用户变量"), (Tab::System, "系统变量")]).line(); // closable(&mut Option<V>) disabled_tabs(&[V])
ui.segmented(&mut self.view).small().children(|g| { g.item(View::List, "列表").icon(IconName::List); g.item(View::Grid, "网格").icon(IconName::Modules); }); // -> bool
ui.toggle_group(&mut self.filter).outline().children(|g| { g.item(F::Changed, "已修改"); });              // value: &mut Option<V>
```
- segmented 方法：`small large w_fill aria_label`；item 方法：`icon icon_only badge hidden`。
- toggle_group 另有 `multi_toggle_group(&mut Vec<V>)`；方法 `outline small large`，item 方法 `icon icon_only`。

表单：`ui.field("变量名").description("..").error(msg).required().children(|ui| { ui.text_input(&mut s); });`，`ui.form()` 也有 `children`。

## 7. 表格、虚拟列表、分页

```rust
pub fn new(title: &'c str) -> TableColumn<'c>;   // 默认宽度 Sizing::FILL，对齐 Align::Start
// TableColumn: w(Sz) w_fill()(最小 40) align(Align) sortable() resizable()
pub fn table(&mut self, columns: &[TableColumn], rows: usize) -> Table;   // #[must_use]，必须 .show
pub fn show(self, row: impl FnMut(&mut TableRow<'_, 'a>, usize)) -> TableResponse;
```
```rust
let cols = [TableColumn::new("名称").w(220).sortable(), TableColumn::new("值"), TableColumn::new("").w(80)];
let vars = &self.vars;   // 先取出只读引用，再可变借用 self.sel，两者是不相交字段
let r = ui.table(&cols, vars.len()).selected(&mut self.sel).h_fill().show(|row, i| {
    row.text(&vars[i].name).mono();
    row.text(&vars[i].value).truncate();
    row.cell(|ui| { if ui.button("").icon(IconName::Copy).icon_only().ghost().small().tooltip("复制").clicked() { ui.copy_text(&vars[i].value); } });
});
if let Some(i) = r.activated() { /* 双击或 Enter */ }
```
- Table 方法：`row_height(Len) h(Sz) h_fill() scrollbar scrollbar_gutter snap_* selected(&mut Option<usize>) selection(&mut BTreeSet<usize>) column_widths(&mut Vec<f32>) sort(&mut Option<Sort>)`。
- 默认高度：按行数自适应，最多 240px，超出则滚动。行数多时用 `h_fill()` 或 `h(..)`。
- TableRow：`text(t) -> Element<Text>`、`cell(|ui| ..) -> R`（任意控件）、`response()`、`tooltip(t)`，每调用一次占一格。
- TableResponse：`response()`（可传给 `context_menu`）、`activated() -> Option<usize>`、`changed()`（选择变化）、`hovered() -> Option<usize>`、`sort_changed()`。
- 排序要自己做：`Sort { column, direction }`，`Sort::ascending(c)`/`descending(c)`，`v.sort_by(|a, b| s.order(a.name.cmp(&b.name)))`。
- 行号是索引；数据被删除或重排后，要自己修正 `selected`。

虚拟列表（只构建可见行）：
```rust
pub fn list(&mut self, count: usize) -> List;
pub fn show(self, row: impl FnMut(&mut Ui<'a>, usize)) -> Response;
ui.list(self.items.len()).h_fill().bordered().row_key(|i| self.items[i].id).show(|ui, i| { ui.text(&self.items[i].name); });
```
- 方法：`row_height estimated_row_height(不定高行) w h h_fill fill bordered rounded_md style stick_to_end scrollbar scrollbar_gutter snap_* scroll_smooth row_key(|i| key)`。
- 定位：`ui.scroll_to_row(&resp, i)`、`ui.top_row(&resp) -> (usize, f32)`、`ui.set_top_row(&resp, i, 0)`。
- 列表没有内置选中状态，要自己画高亮并处理点击。

分页（页码从 0 开始，只有 1 页时不显示）：
```rust
if ui.pagination(&mut self.page, pages).siblings(1).changed() { /* 重新取当前页 */ }  // .simple() 只显示上一页/下一页
```

## 8. 折叠面板与手风琴

```rust
pub fn collapsible(&mut self, title: impl Display) -> Collapsible;  // children(f) -> Option<R>，收起时为 None
ui.collapsible("高级选项").default_open(false).children(|ui| { .. });
ui.collapsible("PATH").open(&mut self.path_open).children(|ui| { .. });   // 受控
```
- 标题只能是文字；不存在在 header 里放按钮的 API。
- 受控：`open(&mut bool)`；非受控初值：`default_open(bool)`。

```rust
ui.accordion().value(&mut self.open_idx).children(|a| {          // value: &mut Option<usize>，单开模式受控
    a.item("用户变量").children(|ui| { .. });
    a.item("系统变量").children(|ui| { .. });
});
```
- 方法：`multiple()`（可同时展开多项，此时没有受控 API）、`value(&mut Option<usize>)`、`default_open(usize)`。

自定义 header（标题加按钮）：自己画一行，再用 `reveal` 做展开动画：
```rust
ui.row().w_fill().gap(8).children(|ui| {
    if ui.button("").icon(if self.open { IconName::ChevronDown } else { IconName::ChevronRight }).icon_only().ghost().small().tooltip("展开").clicked() { self.open = !self.open; }
    ui.text("PATH").font_semibold(); ui.spacer(); ui.button("").icon(IconName::Plus).icon_only().small().tooltip("新增");
});
ui.reveal("path-body", self.open).children(|ui, _shown: f32| { /* 内容 */ });  // -> Option<R>
```

## 9. 对话框、抽屉、弹出层、菜单、提示

对话框按 key 开关（`key: impl Hash`）：
```rust
ui.open_dialog("edit");     // 从下一个 pass 开始显示
ui.close_dialog("edit");    ui.is_dialog_open("edit") -> bool;
ui.dialog_dismissed("edit") -> bool;   // 本帧被 Escape 或点遮罩关闭
```
```rust
ui.dialog("edit").title("编辑变量").children(|ui| {     // -> Option<R>
    ui.text_input(&mut self.draft).autofocus();
    ui.row().w_fill().gap(8).justify_end().children(|ui| {   // 底部按钮行：自己写
        if ui.button("取消").clicked() { ui.close_dialog("edit"); }
        if ui.button("保存").primary().clicked() { save = true; ui.close_dialog("edit"); }
    });
});
```
- Dialog 只有 `title(t) children(f) children_with_viewport(|ui, Option<Rect>| ..)`。
- 不存在：设置宽度的方法（固定 512 逻辑像素，随 text_scale 缩放，最多窗口宽 − 32）和 footer API。

确认框：
```rust
if ui.alert_dialog("del", "删除变量？").description("此操作不可撤销").confirm("删除").cancel("取消").danger().confirmed() { .. }
```
- `confirmed()` 只在确认那一帧返回 true，确认后自动关闭；打开它同样用 `open_dialog("del")`。
- 不调用 `confirmed()` 时，在 Drop 时显示。Escape 取消，点外部无效。

侧边面板：
```rust
ui.sheet("detail").title("详情").side(Side::Right).size(420).children(|ui| { .. });  // 默认从右侧滑出
ui.drawer("log").title("日志").description("..").children(|ui| { .. });              // 底部抽屉；w(Len)
```
两者都用 `open_dialog(key)` 打开。

弹出层与菜单（都锚定在一个 `Response` 上）：
```rust
let more = ui.button("").icon(IconName::More).icon_only().ghost().tooltip("更多").response();
ui.dropdown_menu(&more).children(|ui| {                       // 点击 trigger 打开；side(Side) align(Align)
    if ui.menu_item("复制值").icon(IconName::Copy).clicked() { .. }
    ui.menu_separator();
    if ui.menu_item("删除").danger().clicked() { .. }
});
ui.context_menu(&r.response()).children(|ui| { ui.menu_item("复制名称"); });  // 右键打开，r 是 TableResponse
ui.popover(&btn).w(280).children(|ui| { .. });   // 任意内容；ui.close_popover() 关闭
ui.hover_card(&resp).children(|ui| { .. });
```
- `menu_item(t) -> Element<MenuItem>` 方法：`icon shortcut(Shortcut) action(A) description checked(bool) danger`。
- `submenu(t)` 方法：`icon description disabled children`。另有 `menu_label(t)`、`menu_separator()`。
- 菜单栏：`ui.menu_bar().children(|ui| { ui.menu("文件").children(|ui| { .. }); });`
- 不存在公开的 `popup_button`（它是 `pub(super)` 内部函数）。下拉按钮用 `button` 加 `dropdown_menu`。

提示：
```rust
ui.button("").icon(IconName::Refresh).icon_only().tooltip("刷新");  // Element 上最简单
ui.tooltip(&resp, "文字");
ui.tooltip_with(&resp, "刷新列表").side(Side::Bottom).delay(Duration::from_millis(300)); // Drop 时显示，默认延迟 100ms
ui.tooltip_with(&resp, "刷新列表").children(|ui| { ui.text("刷新").font_medium(); ui.kbd("F5"); }); // 自定义内容，内部控件不可点
```

## 10. 反馈：toast、行内警告、进度、空状态

```rust
pub fn toast(&mut self, text: impl Display) -> Toast;   // Drop 时放置
ui.toast("已保存").success();
ui.toast("写入注册表失败").danger().description(&err).persistent();
ui.toast("已删除 PATH 项").action("撤销", Cmd::Undo);   // 点击后触发 Action，用 ui.action(Cmd::Undo) 接收
```
- 方法：`description tone(Tone) primary success warning danger icon action(label, A) key(k) duration(Duration) persistent()`。
- 默认 Neutral 色加 Info 图标；不存在 `.info()`/`.error()`，错误用 `danger()`。
- 默认 4 秒，带 action 时 8 秒。同一 key（默认就是文本）会更新并重新计时。
- `ui.close_toast(key)`、`ui.set_toast_position(ToastPosition::BottomRight)`（`TopLeft/TopCenter/TopRight/BottomLeft/BottomCenter/BottomRight`）、`ui.set_toast_insets(Edges::all(16))`。

行内警告（满宽带色块）：
```rust
ui.alert("需要管理员权限才能修改系统变量").title("只读").warning().icon(IconName::Shield);
if ui.alert(&msg).danger().closable().closed() { self.err = None; }
```
方法：`title tone primary success warning danger icon closable closed()`。

进度与加载：
```rust
ui.progress(done as f64 / total as f64).w(200);  // 0..=1；传 None 为不确定进度
ui.spinner().size(16);
ui.skeleton().h(20).w_fill();   // 骨架占位，是一个 Container，不调 children 也会放置
```

空状态（Drop 时放置，在剩余空间居中）：
```rust
ui.empty("没有匹配的变量").icon(IconName::Search).description("换个关键词试试").children(|ui| { ui.button("清除搜索"); });
```

## 11. 文件对话框、拖放、剪贴板

```rust
if ui.button("导入").icon(IconName::Upload).clicked() {
    ui.show_file_dialog("import", FileDialog::open_file().title("导入备份").filter("JSON", &["json"]));  // 非阻塞
}
if let Some([path]) = ui.file_dialog_result("import") { self.pending = Some(path.clone()); }   // 只在关闭那一帧有值
match ui.file_dialog_outcome("export") { Some(FileDialogOutcome::Chosen([p])) => {..}, Some(FileDialogOutcome::Cancelled) => {}, _ => {} }
```
- 构造：`FileDialog::open_file() / open_files() / open_folder() / save_file()`。
- 构建方法：`.title(..) .directory(path) .file_name("backup.json") .filter(name, &["ext"])`。
- `FileDialogOutcome::{Chosen(&[PathBuf]), Cancelled, Unavailable}`（non_exhaustive，match 要有 `_` 分支）。
- 不存在 `ui.open_file()` 之类同步方法。

拖放（只在放下那一帧有值）：
```rust
for p in ui.dropped_files() { .. }     // -> &[PathBuf]
let hovering = ui.files_hovering();    // 拖着文件悬停在窗口上，可用来画高亮
ui.dropped_text() -> Option<&str>;  ui.text_hovering() -> bool;
```

剪贴板：
```rust
ui.copy_text(&var.value);                       // impl Display
let s: Option<String> = ui.clipboard_text();    // 另有 copy_image / clipboard_image
```

## 12. 主题、颜色、明暗

`Theme` 是 Copy 结构体，字段全部公开：
- 颜色：`background foreground surface muted muted_foreground border border_strong accent accent_hover accent_active accent_foreground switch_thumb_off secondary secondary_foreground danger danger_hover danger_active danger_foreground success success_foreground warning warning_foreground ring shadow scrim tooltip tooltip_foreground selection`
- 尺寸：`font_size font_size_sm font_size_heading font_size_title text_scale radius_sm radius radius_lg control_height_sm control_height control_height_lg row_height spacing motion motion_effects disabled_opacity`
- 不存在 `info`/`primary` 字段，主色就是 `accent`。

```rust
let accent = Color::hex(0x2563eb);
ui.set_themes(Theme::light().with_accent(accent), Theme::dark().with_accent(accent)); // 立即生效
ui.set_appearance(Appearance::Dark);       // Appearance::{System(默认), Light, Dark}
let t = ui.theme();                         // -> Theme（按值返回，先取出再用）
let dark = ui.theme().is_dark();            // 判断当前是否深色
ui.with_theme(t.compact(), |ui| { .. });   // 子树临时换主题；ui.set_theme(t) 整体替换
```
- Theme 方法：`light() dark() is_dark() with_accent(Color) with_base_color(BaseColor::{Neutral, Stone, Zinc, Gray, Slate}) with_font_size(Len) with_radius(Len) compact() with_text_scale(f32) with_motion_effect(e, bool) with_motion_effects(..) motion_enabled(e) text_size(Len) -> f32`。
- 启动时设置：`Options::new("..").themes(light, dark).appearance(Appearance::System)`，或 `.theme(t)`（只设一套）。
- Ui 没有读取当前 Appearance 设置的 getter；要么用 `is_dark()`，要么自己在 App 中保存。

`Color { pub r, pub g, pub b, pub a: f32 }`（0..=1）：
```rust
const RED: Color = Color::hex(0xdc2626);          // const fn
let bg = t.accent.alpha(0.12);                     // 改透明度，const fn
let mid = t.background.mix(t.accent, 0.2);         // 线性混合
let c = Color { r: 1.0, g: 0.5, b: 0.0, a: 1.0 };  // 不存在 rgb()/rgba() 构造器，用字面量
```

## 13. 字体与缩放

```rust
#[non_exhaustive] pub enum FontSpec { Name(String), Path(PathBuf), Bytes(&'static [u8]), Generic(GenericFamily) }
// GenericFamily::{Serif, SansSerif, Monospace, Cursive, Fantasy, SystemUi}
Options::new("rsenv").font(FontSpec::Name("Microsoft YaHei UI".into()));   // push 到 fonts.ui（第一个能打开的作主字体）
Options::new("rsenv").mono_font(FontSpec::Name("Cascadia Mono".into()));
let mut fs = FontSet::default(); fs.ui.push(FontSpec::Name("Segoe UI".into()));
Options::new("rsenv").fonts(fs);   // 整体替换；FontSet 是 non_exhaustive，不能写结构体字面量
```
- Windows 默认：UI 字体 `segoeui.ttf`，回退 `msyh.ttc`（微软雅黑）/`simsun.ttc`，等宽 `CascadiaMono.ttf`/`consola.ttf`。中文默认就会用雅黑显示，一般不用配置。
- `Generic(SystemUi)` 在 Windows 上是 `Segoe UI` 加 `Microsoft YaHei`；`SansSerif` 是 `Arial` 加 `Microsoft YaHei`。
- `Name` 在 Windows 上先按字体文件名前缀匹配（忽略空格、连字符、下划线和大小写），再按已安装的 family 名匹配，所以 `"Microsoft YaHei UI"`、`"Segoe UI"`、`"Consolas"` 都能找到。
- 配置的字体排在平台默认字体之前，缺字时继续回退到默认字体。
- `FontSet { ui, mono, weights, features, stacks, cjk_language }`；`fonts.add(FontStack) -> FontKind` 注册额外字体，用 `.font(FontKind::Custom(n))` 选用。

缩放：
```rust
Options::new("rsenv").zoom(1.25);                 // 0.5..=3，默认 1
ui.set_zoom(ui.zoom() + 0.1);                     // 运行时调整
Options::new("rsenv").text_scale(TextScale::Fixed(1.0));   // TextScale::{System(默认，跟随系统文字大小), Fixed(f32)}
ui.set_text_scale(TextScale::System);
```

## 14. Action 与快捷键

```rust
cpui::actions! { pub enum Cmd { Save = "save", Refresh = "refresh", Find = "find" } }  // 派生 Debug, Clone, Copy, PartialEq, Eq, Hash，实现 Action
let keymap = Keymap::new().bind("mod-s", Cmd::Save).bind("f5", Cmd::Refresh).bind("mod-f", Cmd::Find);
Options::new("rsenv").keymap(keymap);      // 或运行时 ui.set_keymap(keymap)
```
- `Shortcut::parse` 格式：修饰键和按键用 `-` 连接，不区分大小写，如 `mod-shift-s`。
  - `mod` 在 Windows 上是 Ctrl；其他修饰键有 `ctrl alt shift`，`cmd` 只在 macOS/iOS 上存在。
  - 按键可以是单个字符、`f1`..`f12`、`enter escape tab space backspace delete insert up down left right home end pageup pagedown`。
- debug 构建中，无法解析或已被占用的键会 panic；release 构建跳过无法解析的键。
- Keymap 其他方法：`keys(A) -> impl Iterator<Item = Shortcut>`、`with_overrides::<A>(text) -> (Keymap, Vec<KeymapProblem>)`、`to_text::<A>() -> String`。

```rust
if ui.action(Cmd::Save) { self.save(); }          // 快捷键、绑定的按钮/菜单项或 trigger 都会触发；每次只报告一次
ui.button("保存").action(Cmd::Save);              // 点击时触发；tooltip 自动显示第一个快捷键
ui.menu_item("刷新").action(Cmd::Refresh);
ui.trigger(Cmd::Refresh);                          // 代码触发，下一个 pass 由 ui.action 报告
ui.set_action_enabled(Cmd::Save, self.dirty);      // 连同快捷键和绑定控件一起禁用；每帧在这些控件之前调用
ui.key_for(Cmd::Save) -> Option<Shortcut>;  ui.keymap() -> &Keymap;
```
- 焦点控件自己处理的按键不会触发 action；打开模态对话框时，只有对话框内部的 `ui.action` 调用能收到按键。
- 不用 Action 时可以直接检测：`ui.key_pressed(Key::F5)`、`ui.shortcut_pressed(Shortcut::command('f'))`（`Shortcut::new(c).ctrl().shift().alt()`）。

## 15. 窗口图标与标题

```rust
pub fn from_png(bytes: &[u8]) -> Result<Bitmap, ImageError>;   // 无需 feature；from_jpeg/from_webp 需开启 jpeg/webp feature
let icon = Bitmap::from_png(include_bytes!("../assets/logo.png")).expect("logo.png");
let options = Options::new("rsenv").icon(icon).size(1100, 720).min_size(800, 500).centered().locale(Locale::zh_cn());
cpui::run(options, MyApp::new())
```
- `Options::icon(Bitmap)` 在 Windows 上设置标题栏和任务栏图标。另有 `Bitmap::from_rgba(w, h, rgba) -> Option<Bitmap>`。
- 界面内显示图片：`ui.image(&bitmap)`；Bitmap 要存在 App 里，不要每帧解码。
- 运行时改标题：`ui.set_title(format_args!("rsenv - {}", scope))`，标题不变时重复设置没有开销，可以每帧调用。
- `Locale::zh_cn()` 把内置文案（确定、取消等）改为中文；运行时用 `ui.set_locale(..)`。
- 其他 Options：`position min_size max_size resizable(bool) maximized fullscreen always_on_top decorations transparent visible skip_taskbar parent integrated_title_bar app_id`。
- 运行时窗口控制：`ui.window_size() -> (f32, f32)`、`set_window_size`、`set_window_maximized`、`minimize_window`、`focus_window`、`request_attention`、`set_always_on_top`、`set_fullscreen`、`close_window()`、`request_close()`。

## 16. 常见陷阱

**一帧多 pass。** 每帧最多构建 4 次（`MAX_PASSES = 4`）。源码注释说，点击触发的 action 要到下一个 pass 才为 true，所以 3 次很常见。每个输入事件（点击、按键、拖放、文件对话框结果）只在其中一个 pass 报告，但 `ui()` 里无条件执行的代码每个 pass 都会执行。
- `ui()` 要幂等：不要在其中无条件读注册表、读写文件或启动线程。数据缓存在 App 字段里，只在事件分支（`if clicked`）或 `update` 中修改。
- 计数器、日志等副作用只放在事件分支中。
- `App::paint` 也可能一帧调用多次。

**借用冲突（E0502/E0499）。**
```rust
// 错：Element 持有 &mut ui，链中又借用 ui
ui.text("x").text_color(ui.theme().danger);
// 对：先取出 Copy 值
let t = ui.theme();  ui.text("x").text_color(t.danger);
```
- 构建器持有 `&mut self.field` 时，不能在同一条链中再读这个字段。先算好再传入（见 §6 的 highlight ranges）。
- 闭包会按字段捕获，所以 `.selected(&mut self.sel)` 和闭包中读 `self.vars` 可以共存；但闭包中调用 `self.method()` 会借用整个 self，导致冲突。解决办法：先取局部引用 `let vars = &self.vars;`，或用自由函数，或在闭包中只记录意图，链结束后再处理：
```rust
let mut delete = None;
ui.table(&cols, self.vars.len()).show(|row, i| { row.cell(|ui| if ui.button("删除").clicked() { delete = Some(i); }); });
if let Some(i) = delete { self.vars.remove(i); }   // 循环/链结束后再改集合
```
- `file_dialog_result` 返回的切片借用 ui，调用 ui 的可变方法之前先 `path.clone()`。
- 删除元素可以用 `retain`：`tags.retain(|tag| !ui.badge(tag).closable().closed());`

**children 与返回类型。**
- `Container::children<R>` 返回 R，但 R 不能借用 ui。闭包最后一个表达式若是 `ui.button(..)` 这种 Element，要加 `;`，否则会报生命周期错误。
- match 各分支 Element 类型不同时，用 `drop(ui.text(..))` 统一成 `()`。
- `Dialog / Collapsible / Popover / ContextMenu / DropdownMenu / Menu / AccordionItem / Tooltip` 的 `children` 返回 `Option<R>`（未显示时为 None）。
- `Segmented / ToggleGroup / RadioGroup` 的 children 闭包必须返回 `()`，方法返回 `bool`（值是否改变）。
- `reveal(..).children` 的闭包参数是 `(ui, shown: f32)`。
- `Table` 是 `#[must_use]`，必须 `.show(..)`，否则什么都不显示。`Dialog`、`Collapsible` 等要调 `children` 才显示。`Toast`、`Empty`、`AlertDialog`（未调 `confirmed`）在 Drop 时放置。

**其他。**
- `open_dialog` 从下一个 pass 开始显示；`trigger` 由之后的 pass 中的 `ui.action` 报告。
- Windows 上最小化的窗口不运行 `ui`，后台结果在 `update` 中处理。
- 循环中构建子树要用 `ui.key(id, ..)`，否则增删项目后局部状态和焦点会错位。
- 重写 `App::update` 时要保留 `if app.windows().is_empty() { app.quit(); }`，否则关窗后进程不退出。
- `scroll()` 在滚动方向上的尺寸不随内容增长（源码原话：fill or fix it），必须用 `fill()`/`h_fill()`/`h(..)` 指定。
