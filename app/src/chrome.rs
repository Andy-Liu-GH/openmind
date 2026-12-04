//! 外壳界面：菜单栏、工具条、标签条与它们的绘制细节。
//!
//! 这些函数只做布局与交互反馈，不持有文档状态；一次点击的结果统一用
//! `MenuAction` / `TabAction` 交回窗口层落实。

//! 外壳文字与控件的公共出口：子模块各自成篇，这里只做汇总。

mod menu;
mod tabbar;
mod texts;
mod toolbar;
mod toolbar_icons;

mod menus;
mod menus_view;
mod node_style;
mod style_bar;
pub(crate) use menu::*;
pub(crate) use menus::*;
use menus_view::*;
pub(crate) use node_style::*;
pub(crate) use style_bar::*;
pub(crate) use tabbar::*;
pub(crate) use texts::*;
pub(crate) use toolbar::*;
pub(crate) use toolbar_icons::*;

use crate::i18n::{t, Language};
use crate::shortcuts::ShortcutAction;
use crate::templates::TemplateKind;
use crate::window::{PasswordDialogAction, TAB_HEIGHT};
use crate::{ElementEntry, ElementTarget, Key, MindMapApp};
use om_core::{ElementId, NodeShape, TextRun, TopicId};
use om_layout::LayoutKind;
use std::path::PathBuf;
use winit::keyboard::Key as WinitKey;

/// 标签条上的一项：显示用的短标题与脏标记。
pub(crate) struct TabLabel {
    pub(crate) name: String,
    pub(crate) dirty: bool,
}
impl TabLabel {
    pub(crate) fn of(app: &MindMapApp) -> Self {
        let name = app
            .current_path()
            .and_then(|path| path.file_name())
            .map(|name| name.to_string_lossy().into_owned())
            .unwrap_or_else(|| t("未命名").to_owned());
        Self {
            name,
            dirty: app.is_dirty(),
        }
    }
}
/// 标签条的一次点击，交给窗口层落实。
pub(crate) enum TabAction {
    Activate(usize),
    Close(usize),
    New,
}

/// 顶部菜单栏的一次选择，交给窗口层落实。
pub(crate) enum MenuAction {
    File(FileCommand),
    Key(Key),
    /// 进入节点就地编辑（右键菜单/双击同效）
    Edit,
    ZoomIn,
    ZoomOut,
    Fit,
    CenterSelected,
    ToggleOutline,
    /// 显示/隐藏右下角小地图
    ToggleMinimap,
    /// 切换 Zen 专注模式（批3）
    ToggleZen,
    /// 切换深色外壳（界面配色换到 DARK 色板，文档外观不变）
    ToggleDarkShell,
    ToggleCanvasFollow,
    /// 格式刷：复制选中节点样式 / 结束格式刷
    CopyFormat,
    /// 格式刷（只刷文字）：只套文字色与字号倍率
    CopyFormatText,
    /// 吸管取色：点画布时读屏幕像素填到选中节点
    Eyedropper,
    /// 从内置模板新建文档
    NewFromTemplate(TemplateKind),
    /// 一键整理自由主题到网格（批3）
    TidyFloating,
    /// 切换布局骨架（M03-02~08）
    Layout(LayoutKind),
    /// 设置选中分支自己的布局骨架；None = 重新继承（M03-16）
    BranchLayout(Option<LayoutKind>),
    /// 设置选中节点的形状（M04-05）
    Shape(NodeShape),
    /// 并排对照：选一份文档挂在右侧只读大纲（批19）
    OpenCompare,
    CloseCompare,
    /// 把当前对照差异导出成 Markdown（批20）
    ExportCompareDiff,
    /// 把当前对照差异导出成 Word（批24）
    ExportCompareDiffWord,
    /// 把当前对照差异导出成单文件 HTML（批27）
    ExportCompareDiffHtml,
    /// 把当前对照差异导出成 Excel（批28）
    ExportCompareDiffExcel,
    About,
    /// 打开诊断日志面板（帮助菜单）
    Diagnostics,
    Quit,
    /// 打开/关闭全文搜索
    Search,
    /// 跳到某个搜索结果并高亮
    SearchJump(TopicId),
    SearchClose,
    SearchReplaceAll,
    ToggleBookmark,
    ToggleBookmarkList,
    ToggleReminders,
    BookmarkJump(TopicId),
    BookmarkRemove(TopicId),
    /// 关闭当前文件
    CloseTab,
    /// 在视口中心插入自由主题
    InsertFloating,
    /// 把选中分支渲染成图片放进系统剪贴板
    CopySelectionImage,
    /// 确认加密保存 / 加密打开（批5）
    ConfirmPassword(PasswordDialogAction),
    /// 回滚到指定历史快照（批5）
    RollbackHistory(PathBuf),
    /// 打开版本历史面板（批5）
    OpenHistory,
    /// 给选中节点的子节点自动编号（批2）
    AutoNumber,
    /// 美化选中节点标题（批6）
    BeautifySelection,
    /// 合并选中节点 / 拆分选中节点（批2）
    MergeSelection,
    SplitTopic,
    /// 联系线/外框/概要（M11）
    AddRelationship,
    AddBoundary,
    AddSummary,
    EditElement(ElementTarget),
    DeleteElement(ElementTarget),
    /// 删除选中节点关联的元素
    RemoveElements,
    /// 提交元素文字编辑
    SetElementLabel(ElementTarget, String),
    /// 打开节点信息（备注/标记/标签/超链接）弹窗（M06）
    EditNodeMeta,
    /// 提交节点信息编辑
    SetNodeMeta(TopicId, crate::NodeMeta),
    /// 打开/关闭辅助视图面板（M10）
    ToggleViewPanel,
    /// 打开/关闭右侧属性面板（检查器）
    /// 打开/关闭树形表格视图（批8）
    ToggleTableView,
    /// 表格里点标题选中节点
    SelectFromTable(TopicId),
    /// 表格里折叠/展开某行
    ToggleTableRow(TopicId),
    /// 打开/关闭甘特视图（批8）
    ToggleGantt,
    /// 甘特里点任务条选中节点
    SelectFromGantt(TopicId),
    /// 打开/关闭日历视图（批11）
    ToggleCalendar,
    /// 日历里点格子选中节点
    SelectFromCalendar(TopicId),
    /// 打开任务属性弹窗（批8）
    OpenTaskEditor,
    /// 提交任务属性
    SetTaskAttrs(TopicId, crate::TaskAttrs),
    /// PNG 选项确认后真正执行导出（批9）
    RunPngExport,
    /// 联系线独立样式（批9）
    SetRelationshipStyle(ElementId, om_core::RelationshipStyle),
    /// 切换界面语言（批10）
    SetLanguage(Language),
    /// 按标记/标签筛选（M10-03）
    SetFilter(Option<String>, Option<String>),
    /// 聚焦选中分支（M10-04）
    FocusSelection,
    /// 退出聚焦
    ClearFocus,
    /// 开始演示（M09）
    StartPresentation,
    /// 切换导出范围（M08-07）
    SetExportScope(crate::ExportScope),
    /// 注册 .omd 文件关联（M05-08）
    RegisterAssociation,
    /// 设置选中节点填充色（M04-01）
    SetFill(Option<String>),
    SetGradient(Option<String>),
    /// 设置选中节点文字色（M04-03）
    SetTextColor(Option<String>),
    /// 设置选中节点字号倍率（M04-03）
    SetFontScale(Option<f32>),
    /// 切换主题（M04-07/09/10）
    SetTheme(usize),
    /// 打开局部文字样式弹窗（M13-02）
    OpenRichText,
    /// 提交标题与富文本区间
    SetRichText(TopicId, String, Vec<TextRun>),
    /// 切换某个节点图标（M13-01）
    ToggleIcon(String),
    /// 清空节点图标
    ClearIcons,
    /// 打开公式弹窗（M13-03）
    OpenFormula,
    /// 提交公式源码
    SetFormula(Option<String>),
    /// 插入图片 / 移除图片（M13-04）
    InsertImage,
    RemoveImage,
    /// 添加 / 导出 / 清空附件（M13-04）
    AddAttachment,
    SaveAttachments,
    ClearAttachments,
    /// 打开快捷键设置（M13-05）
    OpenShortcuts,
    /// 恢复某个动作的默认绑定
    ResetShortcut(ShortcutAction),
    /// 恢复全部默认绑定
    ResetAllShortcuts,
    /// 打开外观设置（M14）
    OpenAppearance,
    /// 外观预览：即时生效但不写撤销栈（滑块拖动中每帧调用）
    PreviewDocumentStyle(Box<om_core::DocumentStyle>),
    /// 外观提交：把这一整段预览合并成一条撤销
    CommitDocumentStyle,
    /// 取消外观编辑：未提交的预览无痕回滚，已提交过的恢复并留一条撤销
    CancelDocumentStyle(Box<om_core::DocumentStyle>),
    /// 导出/导入当前外观为 `.omtheme`（批4）
    ExportTheme,
    ImportTheme,
}
