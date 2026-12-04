use crate::localization::LocalizedText;

mod format;
pub(crate) use format::*;

pub(crate) const CLEAR_THE_FILTER_OR_SEARCH_BY_OPERATION_ERROR_MESSAGE_OR: LocalizedText =
    LocalizedText::new(
        "Clear the filter or search by operation, error message, or log level.",
        "清除筛选，或尝试搜索操作、错误内容或日志级别。",
    );
pub(crate) const LOGS_WILL_APPEAR_HERE_AFTER_MIHOMO_STARTS_OR_MANIS_PERFORMS: LocalizedText =
    LocalizedText::new(
        "Logs will appear here after Mihomo starts or Manis performs an operation.",
        "启动 Mihomo 或执行操作后，相关日志会显示在这里。",
    );
pub(crate) const REFRESH_LOG_DATA: LocalizedText =
    LocalizedText::new("Refresh log data", "刷新日志数据");
pub(crate) const SOURCE_ALL: LocalizedText = LocalizedText::new("All", "全部");
pub(crate) const SOURCE_KERNEL: LocalizedText = LocalizedText::new("Kernel", "内核");
pub(crate) const SOURCE_APP: LocalizedText = LocalizedText::new("App", "应用");
pub(crate) const CLEAR: LocalizedText = LocalizedText::new("Clear", "清空");
pub(crate) const APP_TAG: LocalizedText = LocalizedText::new("APP", "应用");
pub(crate) const EXIT_DIRECT: LocalizedText = LocalizedText::new("DIRECT", "直连");
pub(crate) const EXIT_REJECT: LocalizedText = LocalizedText::new("REJECT", "拦截");
pub(crate) const GLOBAL_GROUP_LABEL: LocalizedText = LocalizedText::new("Global", "全局");
pub(crate) const EXIT_IP_PROBE_LABEL: LocalizedText =
    LocalizedText::new("Exit IP probe", "出口探测");
pub(crate) const LOG_ENTRY_COPIED: LocalizedText =
    LocalizedText::new("Log entry copied.", "已复制该条日志。");
pub(crate) const CREATE_RULE: LocalizedText = LocalizedText::new("Create Rule", "创建分流规则");
pub(crate) const COPY_ENTRY: LocalizedText = LocalizedText::new("Copy", "复制此条");
pub(crate) const CLOSE_DETAILS: LocalizedText =
    LocalizedText::new("Close log details", "关闭日志详情");
pub(crate) const NO_RULE: LocalizedText = LocalizedText::new("None", "无规则");
pub(crate) const VISIBLE_LOGS_COPIED: LocalizedText =
    LocalizedText::new("Visible logs copied.", "已复制当前可见日志。");
pub(crate) const COPY_VISIBLE_LOGS: LocalizedText =
    LocalizedText::new("Copy the visible logs", "复制当前可见的日志");
