use crate::localization::LocalizedText;

mod format;
pub(crate) use format::*;

pub(crate) const MANUAL_RULE_ENABLED: LocalizedText =
    LocalizedText::new("Manual rule enabled", "手动规则已启用");
pub(crate) const MANUAL_RULE_DISABLED: LocalizedText =
    LocalizedText::new("Manual rule disabled", "手动规则已禁用");

pub(crate) const ADD_AND_CONDITION: LocalizedText =
    LocalizedText::new("+ Add AND condition", "+ 添加“并且”条件");
pub(crate) const ADD_AN_AND_CONDITION: LocalizedText =
    LocalizedText::new("Add an AND condition", "添加并且条件");
pub(crate) const ADD_A_REMOTE_QX_RULE_SET: LocalizedText =
    LocalizedText::new("Add a remote QX rule set.", "添加一个远程 QX 规则集。");
pub(crate) const ADD_A_SUBSCRIPTION_OR_A_SINGLE_NODE_SOURCE: LocalizedText = LocalizedText::new(
    "Add a subscription or a single-node source.",
    "添加订阅或单节点来源。",
);
pub(crate) const ADD_PROXY_SOURCE: LocalizedText =
    LocalizedText::new("Add proxy source", "添加代理来源");
pub(crate) const ADD_ROUTING_RULE: LocalizedText =
    LocalizedText::new("Add routing rule", "添加分流规则");
pub(crate) const ADD_RULES_TO_SEND_MATCHING_CONNECTIONS_THROUGH_A_POLICY_GROUP: LocalizedText =
    LocalizedText::new(
        "Add rules to send matching connections through a policy group. Rules are evaluated from top to bottom.",
        "添加规则，将匹配的连接交给指定策略组。规则会按从上到下的顺序生效。",
    );
pub(crate) const ADD_RULE_SOURCE: LocalizedText =
    LocalizedText::new("Add rule source", "添加规则来源");
pub(crate) const ADD_SOURCE: LocalizedText = LocalizedText::new("Add source", "添加来源");
pub(crate) const ALREADY_ADDED: LocalizedText = LocalizedText::new("Already added", "已添加");
pub(crate) const AND: LocalizedText = LocalizedText::new("AND", "并且");
pub(crate) const AN_EXISTING_SUBSCRIPTION_MUST_KEEP_AN_HTTP_HTTPS_URL: LocalizedText =
    LocalizedText::new(
        "An existing subscription must keep an HTTP/HTTPS URL",
        "现有订阅必须使用 HTTP/HTTPS URL",
    );
pub(crate) const APPLYING_RULE_SOURCE_STATE: LocalizedText =
    LocalizedText::new("Applying rule source state", "正在应用规则来源状态");
pub(crate) const APPLYING_SUBSCRIPTION_STATE: LocalizedText =
    LocalizedText::new("Applying subscription state", "正在应用订阅状态");
pub(crate) const AUTONOMOUS_SYSTEM: LocalizedText =
    LocalizedText::new("Autonomous system", "自治系统");
pub(crate) const A_RULE_CAN_CONTAIN_AT_MOST_FOUR_CONDITIONS: LocalizedText = LocalizedText::new(
    "A rule can contain at most four conditions",
    "一条规则最多包含四个条件",
);
pub(crate) const BROWSER_USER_AGENT: LocalizedText =
    LocalizedText::new("Browser user agent", "浏览器标识");
pub(crate) const CHANGE_TARGET_POLICY_FOR_THIS_RULE_SOURCE: LocalizedText = LocalizedText::new(
    "Change target policy for this rule source",
    "修改这个规则源的目标策略",
);
pub(crate) const CHOOSE_AN_EXISTING_POLICY_GROUP: LocalizedText =
    LocalizedText::new("Choose an existing policy group", "请选择已有策略组");
pub(crate) const CHOOSE_CONDITION_TYPE: LocalizedText =
    LocalizedText::new("Choose condition type", "选择条件类型");
pub(crate) const CHOOSE_RULE_UPDATE_INTERVAL: LocalizedText =
    LocalizedText::new("Choose rule update interval", "选择规则更新间隔");
pub(crate) const CHOOSE_SUBSCRIPTION_UPDATE_INTERVAL: LocalizedText =
    LocalizedText::new("Choose subscription update interval", "选择订阅更新间隔");
pub(crate) const CHOOSE_TARGET_POLICY: LocalizedText =
    LocalizedText::new("Choose target policy", "选择目标策略");
pub(crate) const CONDITION_1: LocalizedText = LocalizedText::new("Condition 1", "条件 1");
pub(crate) const COULD_NOT_DETERMINE_WHERE_TO_SAVE_RULES: LocalizedText = LocalizedText::new(
    "Could not determine where to save rules",
    "无法确定规则保存位置",
);
pub(crate) const COULD_NOT_DETERMINE_WHERE_TO_SAVE_THE_NODE: LocalizedText = LocalizedText::new(
    "Could not determine where to save the node",
    "无法确定节点保存位置",
);
pub(crate) const COULD_NOT_DETERMINE_WHERE_TO_SAVE_THE_RULE_SOURCE: LocalizedText =
    LocalizedText::new(
        "Could not determine where to save the rule source",
        "无法确定规则源的保存位置",
    );
pub(crate) const COULD_NOT_READ_MANUAL_RULES: LocalizedText =
    LocalizedText::new("Could not read manual rules: ", "无法读取手动分流规则：");
pub(crate) const COULD_NOT_UPDATE_SOURCE: LocalizedText =
    LocalizedText::new("Could not update source", "无法更新来源");
pub(crate) const COUNTRY_OR_REGION: LocalizedText =
    LocalizedText::new("Country or region", "国家或地区");
pub(crate) const CURRENT: LocalizedText = LocalizedText::new("Current", "当前");
pub(crate) const DAILY: LocalizedText = LocalizedText::new("Daily", "每天");
pub(crate) const DESTINATION_PORT: LocalizedText =
    LocalizedText::new("Destination port", "目标端口");
pub(crate) const DISABLED: LocalizedText = LocalizedText::new("Disabled", "已禁用");
pub(crate) const SOURCE_DISABLED_LABEL: LocalizedText = LocalizedText::new("Disabled", "未启用");
pub(crate) const DOMAIN_CONTAINS_KEYWORD: LocalizedText =
    LocalizedText::new("Domain contains keyword", "域名中包含关键词");
pub(crate) const DOMAIN_SUFFIX: LocalizedText = LocalizedText::new("Domain suffix", "域名后缀");
pub(crate) const DOWNLOADING_AND_PARSING_QX_RULES: LocalizedText =
    LocalizedText::new("Downloading and parsing QX rules", "正在下载并解析 QX 规则");
pub(crate) const DOWNLOAD_OR_UPDATE_THE_MANIS_MANAGED_MIHOMO_CORE: LocalizedText =
    LocalizedText::new(
        "Download or update the Manis-managed Mihomo core",
        "下载或更新 Manis 托管的 Mihomo 内核",
    );
pub(crate) const EDIT_PROXY_SOURCE: LocalizedText =
    LocalizedText::new("Edit proxy source", "编辑代理来源");
pub(crate) const EDIT_ROUTING_RULE: LocalizedText =
    LocalizedText::new("Edit routing rule", "编辑分流规则");
pub(crate) const EDIT_RULE_SOURCE: LocalizedText =
    LocalizedText::new("Edit rule source", "编辑规则来源");
pub(crate) const EDIT_THIS_RULE_SOURCE: LocalizedText =
    LocalizedText::new("Edit this rule source", "编辑这个规则来源");
pub(crate) const EDIT_THIS_SINGLE_NODE_SOURCE: LocalizedText =
    LocalizedText::new("Edit this single-node source", "编辑这个单节点来源");
pub(crate) const EDIT_THIS_SUBSCRIPTION: LocalizedText =
    LocalizedText::new("Edit this subscription", "编辑这个订阅");
pub(crate) const ENTER_AN_ASN_NUMBER_SUCH_AS_6185: LocalizedText = LocalizedText::new(
    "Enter an ASN number such as 6185",
    "请输入 ASN 数字，例如 6185",
);
pub(crate) const ENTER_AN_IPV4_CIDR_SUCH_AS_192_168_0_1: LocalizedText = LocalizedText::new(
    "Enter an IPv4 CIDR such as 192.168.0.1/24",
    "请输入 IPv4 CIDR，例如 192.168.0.1/24",
);
pub(crate) const ENTER_AN_IPV6_CIDR_SUCH_AS_2001_4860_4860_8888: LocalizedText = LocalizedText::new(
    "Enter an IPv6 CIDR such as 2001:4860:4860::8888/32",
    "请输入 IPv6 CIDR，例如 2001:4860:4860::8888/32",
);
pub(crate) const ENTER_A_DESTINATION_PORT_BETWEEN_1_AND_65535: LocalizedText = LocalizedText::new(
    "Enter a destination port between 1 and 65535",
    "请输入 1 到 65535 之间的目标端口",
);
pub(crate) const ENTER_A_DOMAIN_PATTERN_SUCH_AS_EXAMPLE_COM: LocalizedText = LocalizedText::new(
    "Enter a domain pattern such as *.example.com",
    "请输入域名模式，例如 *.example.com",
);
pub(crate) const ENTER_A_FULL_PROCESS_PATH_SUCH_AS_APPLICATIONS_EXAMPLE_APP: LocalizedText =
    LocalizedText::new(
        "Enter a full process path, such as /Applications/Example.app/Contents/MacOS/Example",
        "请输入进程的完整路径，例如 /Applications/Example.app/Contents/MacOS/Example",
    );
pub(crate) const ENTER_A_MATCH_PARAMETER: LocalizedText =
    LocalizedText::new("Enter a match parameter", "请输入匹配参数");
pub(crate) const ENTER_A_PLAIN_DOMAIN_SUCH_AS_EXAMPLE_COM: LocalizedText = LocalizedText::new(
    "Enter a plain domain such as example.com",
    "请输入纯域名，例如 example.com",
);
pub(crate) const ENTER_A_PROCESS_NAME_SUCH_AS_AGY: LocalizedText =
    LocalizedText::new("Enter a process name such as agy", "请输入进程名，例如 agy");
pub(crate) const ENTER_A_SOURCE_NAME: LocalizedText =
    LocalizedText::new("Enter a source name", "请输入来源名称");
pub(crate) const ENTER_A_TWO_LETTER_COUNTRY_CODE_SUCH_AS_US: LocalizedText = LocalizedText::new(
    "Enter a two-letter country code such as US",
    "请输入两位国家代码，例如 US",
);
pub(crate) const ENTER_A_VALID_HTTPS_RULE_URL: LocalizedText = LocalizedText::new(
    "Enter a valid HTTPS rule URL",
    "请输入有效的 HTTPS 规则地址",
);
pub(crate) const EVERY_12_HOURS: LocalizedText = LocalizedText::new("Every 12 hours", "每 12 小时");
pub(crate) const EVERY_1_HOUR: LocalizedText = LocalizedText::new("Every 1 hour", "每 1 小时");
pub(crate) const EVERY_6_HOURS: LocalizedText = LocalizedText::new("Every 6 hours", "每 6 小时");
pub(crate) const EXACT_DOMAIN: LocalizedText = LocalizedText::new("Exact domain", "完整域名");
pub(crate) const FAILED_TO_CHANGE_RULE_SOURCE_STATE: LocalizedText =
    LocalizedText::new("Failed to change rule source state", "规则来源状态修改失败");
pub(crate) const FAILED_TO_CHANGE_SUBSCRIPTION_STATE: LocalizedText =
    LocalizedText::new("Failed to change subscription state", "订阅状态修改失败");
pub(crate) const FAILED_TO_REMOVE_SOURCE: LocalizedText =
    LocalizedText::new("Failed to remove source", "移除来源失败");
pub(crate) const FAILED_TO_SAVE_RULE_SOURCE_POLICY: LocalizedText =
    LocalizedText::new("Failed to save rule source policy", "规则源策略保存失败");
pub(crate) const FALLBACK_ALWAYS_LAST: LocalizedText =
    LocalizedText::new("Fallback · always last", "兜底规则 · 始终最后");
pub(crate) const FALLBACK_FOR_TRAFFIC_NOT_MATCHED_ABOVE: LocalizedText = LocalizedText::new(
    "Fallback for traffic not matched above",
    "兜底处理此前未命中的流量",
);
pub(crate) const FILE_DOWNLOADED_BUT_NO_RECOGNIZABLE_QX_DOMAIN_RULES_WERE_FOUND: LocalizedText =
    LocalizedText::new(
        "File downloaded, but no recognizable QX domain rules were found",
        "文件已下载，但没有可识别的 QX 域名规则",
    );
pub(crate) const FINAL_CANNOT_BE_COMBINED_WITH_ANOTHER_CONDITION: LocalizedText =
    LocalizedText::new(
        "FINAL cannot be combined with another condition",
        "FINAL 不能和其他匹配条件组合",
    );
pub(crate) const FINAL_DOES_NOT_NEED_A_MATCH_PARAMETER: LocalizedText = LocalizedText::new(
    "FINAL does not need a match parameter",
    "FINAL 不需要匹配参数",
);
pub(crate) const FOLLOW_SYSTEM: LocalizedText = LocalizedText::new("Follow system", "跟随系统");
pub(crate) const SIMPLIFIED_CHINESE_ENDONYM: &str = "中文";
pub(crate) const GENERAL: LocalizedText = LocalizedText::new("General", "通用");
pub(crate) const GLOBAL_EXIT: LocalizedText = LocalizedText::new("Global exit", "全局出口");
pub(crate) const INSTALLED: LocalizedText = LocalizedText::new("Installed", "已安装");
pub(crate) const INTERFACE_LANGUAGE: LocalizedText =
    LocalizedText::new("Interface language", "界面语言");
pub(crate) const IPV4_ADDRESS_RANGE: LocalizedText =
    LocalizedText::new("IPv4 address range", "IPv4 地址段");
pub(crate) const IPV6_ADDRESS_RANGE: LocalizedText =
    LocalizedText::new("IPv6 address range", "IPv6 地址段");
pub(crate) const LANGUAGE_CHANGED_BUT_COULD_NOT_BE_SAVED: LocalizedText = LocalizedText::new(
    "Language changed but could not be saved",
    "界面语言已切换，但保存失败",
);
pub(crate) const LANGUAGE_CHANGED_FOR_THIS_SESSION_DATA_DIRECTORY_UNAVAILABLE: LocalizedText =
    LocalizedText::new(
        "Language changed for this session; data directory unavailable.",
        "界面语言已在本次会话生效；无法确定保存位置。",
    );
pub(crate) const LANGUAGE_SAVED: LocalizedText =
    LocalizedText::new("Language saved", "界面语言已保存");
pub(crate) const LAUNCH_AT_LOGIN: LocalizedText =
    LocalizedText::new("Launch at login", "登录时自动启动");
pub(crate) const STARTUP: LocalizedText = LocalizedText::new("Startup", "启动");
pub(crate) const AUTO_CONNECT_ON_STARTUP: LocalizedText =
    LocalizedText::new("Start connected", "启动时自动连接");
pub(crate) const STARTUP_SETTING_COULD_NOT_BE_SAVED: LocalizedText =
    LocalizedText::new("The startup setting could not be saved", "启动设置保存失败");
pub(crate) const STARTUP_SETTING_DATA_DIRECTORY_UNAVAILABLE: LocalizedText = LocalizedText::new(
    "The startup setting cannot be saved because the data directory is unavailable.",
    "无法保存启动设置：数据目录不可用。",
);
pub(crate) const STARTUP_SETTING_FAILED: LocalizedText =
    LocalizedText::new("Could not update the startup setting", "无法更新启动设置");
pub(crate) const STARTUP_SETTING_SAVED: LocalizedText =
    LocalizedText::new("Startup setting saved", "启动设置已保存");
pub(crate) const LAST_UPDATE_FAILED: LocalizedText =
    LocalizedText::new("Last update failed", "上次更新失败");
pub(crate) const MANUAL: LocalizedText = LocalizedText::new("Manual", "手动");
pub(crate) const MANUAL_RULES_UPDATED: LocalizedText =
    LocalizedText::new("Manual rules updated", "手动分流规则已更新");
pub(crate) const MANUAL_RULE_REMOVED: LocalizedText =
    LocalizedText::new("Manual rule removed", "手动规则已删除");
pub(crate) const MATCHES_ONLY_AFTER_EVERY_RULE_ABOVE_MISSES: LocalizedText = LocalizedText::new(
    "Matches only after every rule above misses",
    "仅在上方所有规则均未命中时生效",
);
pub(crate) const NEVER_UPDATED: LocalizedText = LocalizedText::new("Never updated", "从未更新");
pub(crate) const NODE_NAME: LocalizedText = LocalizedText::new("Node name", "节点名称");
pub(crate) const NOT_INSTALLED: LocalizedText = LocalizedText::new("Not installed", "尚未安装");
pub(crate) const NO_EXACT_KERNEL_EQUIVALENT: LocalizedText =
    LocalizedText::new("No exact kernel equivalent", "内核无精确等价规则");
pub(crate) const NO_PROXY_SOURCES: LocalizedText =
    LocalizedText::new("No proxy sources", "暂无代理来源");
pub(crate) const NO_RECOGNIZABLE_DOMAIN_RULES: LocalizedText =
    LocalizedText::new("No recognizable domain rules", "没有可识别的域名规则");
pub(crate) const NO_ROUTING_RULES_YET: LocalizedText =
    LocalizedText::new("No routing rules yet", "还没有分流规则");
pub(crate) const NO_RULE_SOURCES: LocalizedText =
    LocalizedText::new("No rule sources", "暂无规则源");
pub(crate) const ONLY_ONE_FINAL_RULE_CAN_BE_CONFIGURED: LocalizedText = LocalizedText::new(
    "Only one FINAL rule can be configured",
    "只能配置一条 FINAL 规则",
);
pub(crate) const OTHER_SAFELY_READABLE_SOURCES_ARE_KEPT_CHECK_THE_USER_DATA: LocalizedText =
    LocalizedText::new(
        "Other safely readable sources are kept; check the user data directory permissions.",
        "其余可安全读取的来源仍然保留；可检查用户数据目录权限。",
    );
pub(crate) const POLICY_GROUP_AFTER_MATCH: LocalizedText =
    LocalizedText::new("Policy group after match", "命中后的策略组");
pub(crate) const PROCESSING: LocalizedText = LocalizedText::new("Processing…", "正在处理…");
pub(crate) const PROCESS_NAME: LocalizedText = LocalizedText::new("Process name", "进程名");
pub(crate) const PROCESS_PATH: LocalizedText = LocalizedText::new("Process path", "进程路径");
pub(crate) const PROXY_SOURCES: LocalizedText = LocalizedText::new("Proxy sources", "代理来源");
pub(crate) const QX_RULES_NOT_IMPORTED_NO_RECOGNIZABLE_DOMAIN_RULES: LocalizedText =
    LocalizedText::new(
        "QX rules not imported: no recognizable domain rules",
        "QX 规则未导入：没有可识别的域名规则",
    );
pub(crate) const QX_RULE_DOWNLOAD_FAILED: LocalizedText =
    LocalizedText::new("QX rule download failed", "QX 规则下载失败");
pub(crate) const QX_RULE_SAVE_FAILED: LocalizedText =
    LocalizedText::new("QX rule save failed", "QX 规则保存失败");
pub(crate) const QX_RULE_UPDATE_FAILED: LocalizedText =
    LocalizedText::new("QX rule update failed", "QX 规则更新失败");
pub(crate) const REMOTE_QX_RULE_REMOVAL_FAILED: LocalizedText =
    LocalizedText::new("Remote QX rule removal failed", "远程 QX 规则移除失败");
pub(crate) const REMOTE_QX_RULE_UPDATE_FAILED: LocalizedText =
    LocalizedText::new("Remote QX rule update failed", "远程 QX 规则更新失败");
pub(crate) const REMOVE: LocalizedText = LocalizedText::new("Remove", "移除");
pub(crate) const REMOVE_CONDITION: LocalizedText =
    LocalizedText::new("Remove condition", "移除条件");
pub(crate) const REMOVE_SINGLE_NODE_SOURCE: LocalizedText =
    LocalizedText::new("Remove single-node source", "移除单节点来源");
pub(crate) const REMOVE_THIS_CONDITION: LocalizedText =
    LocalizedText::new("Remove this condition", "移除这个条件");
pub(crate) const REMOVE_THIS_SUBSCRIPTION: LocalizedText =
    LocalizedText::new("Remove this subscription", "移除这个订阅");
pub(crate) const REMOVING: LocalizedText = LocalizedText::new("Removing…", "正在移除…");
pub(crate) const REMOVING_REMOTE_QX_RULES: LocalizedText =
    LocalizedText::new("Removing remote QX rules", "正在移除远程 QX 规则");
pub(crate) const RULE_GROUP_MOVED_DOWN: LocalizedText =
    LocalizedText::new("Rule group moved down", "规则分组已下移");
pub(crate) const RULE_GROUP_MOVED_UP: LocalizedText =
    LocalizedText::new("Rule group moved up", "规则分组已上移");
pub(crate) const FINISH_RULE_EDIT_FIRST: LocalizedText = LocalizedText::new(
    "Save or cancel the current rule edit before deleting a rule",
    "请先保存或取消正在编辑的规则，再删除规则",
);
pub(crate) const RULE_GROUP_ORDER_UPDATED: LocalizedText =
    LocalizedText::new("Rule group order updated", "规则分组顺序已更新");
pub(crate) const RULE_SOURCES: LocalizedText = LocalizedText::new("Rule sources", "规则来源");
pub(crate) const RULE_SOURCE_ALREADY_EXISTS_NO_DUPLICATE_WAS_ADDED: LocalizedText =
    LocalizedText::new(
        "Rule source already exists; no duplicate was added",
        "规则源已存在，未重复添加",
    );
pub(crate) const RULE_SOURCE_DISABLED: LocalizedText =
    LocalizedText::new("Rule source disabled", "规则来源已停用");
pub(crate) const RULE_SOURCE_ENABLED: LocalizedText =
    LocalizedText::new("Rule source enabled", "规则来源已启用");
pub(crate) const RULE_SOURCE_POLICY_SET_TO: LocalizedText =
    LocalizedText::new("Rule source policy set to", "规则源策略已设为");
pub(crate) const RULE_URL: LocalizedText = LocalizedText::new("Rule URL", "规则 URL");
pub(crate) const RUNTIME: LocalizedText = LocalizedText::new("Runtime", "运行内核");
pub(crate) const SAVING: LocalizedText = LocalizedText::new("Saving…", "保存中…");
pub(crate) const SAVING_RULE_SOURCE_POLICY: LocalizedText =
    LocalizedText::new("Saving rule source policy", "正在保存规则源策略");
pub(crate) const SECURELY_DOWNLOADING_PARSING_AND_WRITING_LOCALLY: LocalizedText =
    LocalizedText::new(
        "Securely downloading, parsing, and writing locally…",
        "正在安全下载、解析并写入本机…",
    );
pub(crate) const SELECT_LANGUAGE: LocalizedText =
    LocalizedText::new("Select language", "选择界面语言");
pub(crate) const SINGLE_NODE: LocalizedText = LocalizedText::new("Single node", "单节点");
pub(crate) const SINGLE_NODE_SOURCE: LocalizedText =
    LocalizedText::new("Single node", "单节点来源");
pub(crate) const SINGLE_NODE_SOURCE_REMOVED: LocalizedText =
    LocalizedText::new("Single-node source removed", "单节点来源已移除");
pub(crate) const SINGLE_NODE_SOURCE_SAVE_FAILED: LocalizedText =
    LocalizedText::new("Single-node source save failed", "单节点来源保存失败");
pub(crate) const SINGLE_NODE_SOURCE_UPDATED: LocalizedText =
    LocalizedText::new("Single-node source updated", "单节点来源已更新");
pub(crate) const SOME_LOCAL_SOURCES_COULD_NOT_BE_RESTORED: LocalizedText = LocalizedText::new(
    "Some local sources could not be restored",
    "部分本地来源未能恢复",
);
pub(crate) const SOURCE_NAME: LocalizedText = LocalizedText::new("Source name", "来源名称");
pub(crate) const RULE_SOURCE_NAME_PLACEHOLDER: LocalizedText =
    LocalizedText::new("Leave blank to use the default name", "留空使用默认名称");
pub(crate) const SOURCE_RECOGNITION_FAILED: LocalizedText =
    LocalizedText::new("Source recognition failed", "来源识别失败");
pub(crate) const SOURCE_TYPE: LocalizedText = LocalizedText::new("Source type", "来源类型");
pub(crate) const SOURCE_URL: LocalizedText = LocalizedText::new("Source URL", "来源 URL");
pub(crate) const SUBSCRIPTION: LocalizedText = LocalizedText::new("Subscription", "订阅来源");
pub(crate) const SUBSCRIPTION_DISABLED: LocalizedText =
    LocalizedText::new("Subscription disabled", "订阅已停用");
pub(crate) const SUBSCRIPTION_ENABLED: LocalizedText =
    LocalizedText::new("Subscription enabled", "订阅已启用");
pub(crate) const TARGET_POLICY: LocalizedText = LocalizedText::new("Target policy", "目标策略");
pub(crate) const THE_PARAMETER_CANNOT_CONTAIN_COMMAS_TABS_OR_LINE_BREAKS: LocalizedText =
    LocalizedText::new(
        "The parameter cannot contain commas, tabs, or line breaks",
        "参数不能包含逗号、制表符或换行",
    );
pub(crate) const THE_SAME_CONDITION_APPEARS_MORE_THAN_ONCE: LocalizedText = LocalizedText::new(
    "The same condition appears more than once",
    "同一个匹配条件不能重复添加",
);
pub(crate) const THIS_MANUAL_RULE_ALREADY_EXISTS: LocalizedText =
    LocalizedText::new("This manual rule already exists", "这条手动规则已经存在");
pub(crate) const THIS_RULE_TYPE_CANNOT_BE_MATCHED_EXACTLY_BY_THE_CURRENT: LocalizedText =
    LocalizedText::new(
        "This rule type cannot be matched exactly by the current kernel",
        "当前内核无法精确匹配这种规则类型",
    );
pub(crate) const THIS_SOURCE_MUST_REMAIN_A_SINGLE_NODE_SHARE_LINK: LocalizedText =
    LocalizedText::new(
        "This source must remain a single-node share link",
        "此来源必须保持为单节点分享链接",
    );
pub(crate) const UPDATED_JUST_NOW: LocalizedText =
    LocalizedText::new("Updated just now", "刚刚更新");
pub(crate) const UPDATE_FAILED: LocalizedText = LocalizedText::new("Update failed", "更新失败");
pub(crate) const UPDATE_INTERVAL: LocalizedText = LocalizedText::new("Update interval", "更新间隔");
pub(crate) const UPDATE_NOW: LocalizedText = LocalizedText::new("Update now", "立即更新");
pub(crate) const UPDATE_THIS_SUBSCRIPTION_NOW: LocalizedText =
    LocalizedText::new("Update this subscription now", "立即更新这个订阅");
pub(crate) const UPDATING: LocalizedText = LocalizedText::new("Updating…", "更新中…");
pub(crate) const UPDATE_STATUS: LocalizedText = LocalizedText::new("Updating…", "正在更新…");
pub(crate) const UPDATING_REMOTE_QX_RULES: LocalizedText =
    LocalizedText::new("Updating remote QX rules", "正在更新远程 QX 规则");
pub(crate) const US: LocalizedText = LocalizedText::new("US", "US（国家代码）");
pub(crate) const USE_THIS_SOURCE: LocalizedText =
    LocalizedText::new("Use this source", "使用此来源");
pub(crate) const VALIDATING_AND_SAVING_SINGLE_NODE_SOURCE: LocalizedText = LocalizedText::new(
    "Validating and saving single-node source",
    "正在验证并保存单节点来源",
);
pub(crate) const WILDCARD_DOMAIN: LocalizedText =
    LocalizedText::new("Wildcard domain", "通配符域名");

// Local rule groups: a name, one target policy and their own rules, saved without a URL.

pub(crate) const ADD_LOCAL_RULE_GROUP: LocalizedText =
    LocalizedText::new("Add group", "添加规则组");
pub(crate) const ADD_RULE_TO_THIS_GROUP: LocalizedText =
    LocalizedText::new("Add rule to this group", "为这个规则组添加规则");
pub(crate) const DELETE_LOCAL_RULE_GROUP: LocalizedText =
    LocalizedText::new("Delete rule group", "删除规则组");
pub(crate) const EDIT_LOCAL_RULE_GROUP: LocalizedText =
    LocalizedText::new("Edit rule group", "编辑规则组");
pub(crate) const FINAL_IS_ONLY_AVAILABLE_IN_THE_MANUAL_RULE_LIST: LocalizedText =
    LocalizedText::new(
        "FINAL is only available in the manual rule list",
        "FINAL 只能放在手动规则列表中",
    );
pub(crate) const LOCAL_RULE_GROUP: LocalizedText =
    LocalizedText::new("Local rule group", "本地规则组");
pub(crate) const LOCAL_RULE_GROUP_ENABLED: LocalizedText =
    LocalizedText::new("Group enabled", "规则组启用");
pub(crate) const LOCAL_RULE_GROUP_NAME: LocalizedText =
    LocalizedText::new("Group name", "规则组名称");
pub(crate) const LOCAL_RULE_GROUP_NAME_PLACEHOLDER: LocalizedText =
    LocalizedText::new("For example: Streaming", "例如：流媒体");
pub(crate) const LOCAL_RULE_GROUP_NAME_REQUIRED: LocalizedText =
    LocalizedText::new("Enter a group name", "请输入规则组名称");
pub(crate) const LOCAL_RULE_GROUP_SAVE_FAILED: LocalizedText =
    LocalizedText::new("The rule group could not be saved", "无法保存规则组");
pub(crate) const LOCAL_RULE_GROUP_TARGET_REQUIRED: LocalizedText = LocalizedText::new(
    "Choose a target policy for this group",
    "请为这个规则组选择目标策略",
);

// Proxy server DNS (DoH) resolution for proxy node hostnames.

pub(crate) const PROXY_DNS_TITLE: LocalizedText =
    LocalizedText::new("Node DNS (DoH)", "节点域名解析（DoH）");
pub(crate) const PROXY_DNS_ADD: LocalizedText = LocalizedText::new("Add DoH", "添加 DoH");
pub(crate) const PROXY_DNS_TAG_CUSTOM: LocalizedText = LocalizedText::new("Custom", "自定义");
pub(crate) const PROXY_DNS_TAG_DEFAULT: LocalizedText = LocalizedText::new("Default", "默认");
pub(crate) const PROXY_DNS_ENABLED: LocalizedText = LocalizedText::new("Enabled", "已启用");
pub(crate) const PROXY_DNS_CUSTOM_SUBTITLE: LocalizedText = LocalizedText::new(
    "Custom list takes priority over subscription and built-in DoH.",
    "优先使用勾选的自定义 DoH 解析节点域名，覆盖订阅与默认值。",
);
pub(crate) const PROXY_DNS_CUSTOM_FALLBACK_SUBTITLE: LocalizedText = LocalizedText::new(
    "All entries are unchecked; falling back to built-in public DoH.",
    "当前未勾选任何条目，已自动回退到内置公共 DoH。",
);
pub(crate) const PROXY_DNS_SUBSCRIPTION_SUBTITLE: LocalizedText = LocalizedText::new(
    "Discovered from enabled subscriptions and preserved if a refresh omits them.",
    "来自已启用订阅的 proxy-server-nameserver；刷新未返回时自动保留。",
);
pub(crate) const PROXY_DNS_DEFAULT_SUBTITLE: LocalizedText = LocalizedText::new(
    "No subscription DoH is present; using built-in public DoH.",
    "当前订阅未提供私有 DoH，当前使用内置公共 DoH。",
);
pub(crate) const PROXY_DNS_COPY: LocalizedText = LocalizedText::new("Copy", "复制");
pub(crate) const PROXY_DNS_COPIED: LocalizedText =
    LocalizedText::new("Node DNS servers copied", "已复制节点 DoH 列表");
pub(crate) const PROXY_DNS_EDIT: LocalizedText = LocalizedText::new("Edit", "编辑");
pub(crate) const PROXY_DNS_EDIT_THIS: LocalizedText =
    LocalizedText::new("Edit this DoH server", "编辑这条 DoH 服务器");
pub(crate) const PROXY_DNS_REMOVE_THIS: LocalizedText =
    LocalizedText::new("Remove this DoH server", "移除这条 DoH 服务器");
pub(crate) const PROXY_DNS_PLACEHOLDER: LocalizedText = LocalizedText::new(
    "https://example.com/dns-query",
    "输入 https:// 开头的 DoH 地址，例如 https://223.5.5.5/dns-query",
);
pub(crate) const PROXY_DNS_INVALID_URL: LocalizedText = LocalizedText::new(
    "Enter a valid https:// DoH URL without spaces.",
    "请输入有效的 https:// DoH 地址（不能包含空格）。",
);
pub(crate) const PROXY_DNS_DUPLICATE: LocalizedText = LocalizedText::new(
    "This DoH server is already in the list.",
    "列表中已存在这条 DoH 地址。",
);
pub(crate) const PROXY_DNS_SAVE: LocalizedText = LocalizedText::new("Save", "保存");
pub(crate) const PROXY_DNS_SAVING: LocalizedText = LocalizedText::new("Applying…", "正在应用…");
pub(crate) const PROXY_DNS_RESET_AUTO: LocalizedText =
    LocalizedText::new("Reset to auto", "恢复自动");
pub(crate) const PROXY_DNS_APPLYING: LocalizedText =
    LocalizedText::new("Applying node DNS settings", "正在应用节点域名解析设置");
pub(crate) const PROXY_DNS_STORE_UNAVAILABLE: LocalizedText = LocalizedText::new(
    "Node DNS settings could not be saved because the data directory is unavailable",
    "数据目录不可用，无法保存节点域名解析设置",
);
pub(crate) const PROXY_DNS_SAVE_FAILED: LocalizedText = LocalizedText::new(
    "Node DNS settings could not be saved",
    "无法保存节点域名解析设置",
);

// Built-in Tailscale outbound settings.

pub(crate) const TAILSCALE_TITLE: LocalizedText = LocalizedText::new("Tailscale", "Tailscale");
pub(crate) const TAILSCALE_SUBTITLE: LocalizedText = LocalizedText::new(
    "Connect directly to your Tailnet inside Mihomo without affecting global proxy rules.",
    "在内核内部直连 Tailscale 内网，精准分流家庭 NAS 与子网，不影响全局代理与国内直连。",
);
pub(crate) const TAILSCALE_TAB_INFO: LocalizedText = LocalizedText::new("Info", "信息");
pub(crate) const TAILSCALE_TAB_SETTINGS: LocalizedText = LocalizedText::new("Settings", "设置");
pub(crate) const TAILSCALE_ENABLED: LocalizedText =
    LocalizedText::new("Enable built-in Tailscale", "启用内置 Tailscale");
pub(crate) const TAILSCALE_STATUS_DISABLED: LocalizedText = LocalizedText::new("Off", "未启用");
pub(crate) const TAILSCALE_STATUS_CONNECTING: LocalizedText =
    LocalizedText::new("Connecting…", "连接中…");
pub(crate) const TAILSCALE_STATUS_CONNECTED: LocalizedText =
    LocalizedText::new("Connected", "已连接");
pub(crate) const TAILSCALE_STATUS_NEEDS_AUTH: LocalizedText =
    LocalizedText::new("Needs auth", "需要认证");
pub(crate) const TAILSCALE_STATUS_ERROR: LocalizedText = LocalizedText::new("Error", "异常");
pub(crate) const TAILSCALE_LOCAL_IP: LocalizedText =
    LocalizedText::new("This device IP", "本机 IP");
pub(crate) const TAILSCALE_IP_UNASSIGNED: LocalizedText =
    LocalizedText::new("Waiting for Tailscale IP…", "正在自动获取本机 IP…");
pub(crate) const TAILSCALE_IP_OFF: LocalizedText = LocalizedText::new("Not connected", "尚未连接");
pub(crate) const TAILSCALE_IP_COPIED: LocalizedText =
    LocalizedText::new("Tailscale IP copied", "已复制 Tailscale IP");
pub(crate) const TAILSCALE_ROUTING_LABEL: LocalizedText =
    LocalizedText::new("Active routes", "生效分流");
pub(crate) const TAILSCALE_BUILTIN_ROUTES_SHORT: LocalizedText = LocalizedText::new(
    "Built-in: 100.64.0.0/10 · fd7a:115c:a1e0::/48 · tailnet *.ts.net",
    "内置：100.64.0.0/10 · fd7a:115c:a1e0::/48 · 本组网 *.ts.net",
);
pub(crate) const TAILSCALE_EXIT_NODE_OFF: LocalizedText = LocalizedText::new("Not used", "未启用");
pub(crate) const TAILSCALE_VIEW_CONNECTIONS: LocalizedText =
    LocalizedText::new("Tailscale connections", "查看 Tailscale 连接");
pub(crate) const TAILSCALE_VIEW_LOGS: LocalizedText =
    LocalizedText::new("Tailscale logs", "查看 Tailscale 日志");
pub(crate) const TAILSCALE_GO_TO_SETTINGS: LocalizedText =
    LocalizedText::new("Open Settings", "前往设置");
pub(crate) const TAILSCALE_FIRST_SETUP_HINT: LocalizedText = LocalizedText::new(
    "Enter a Tailscale Auth Key below, then click Save & Connect.",
    "首次启用请先填写下方 Auth Key，再点击「保存并连接」。",
);
pub(crate) const TAILSCALE_AUTH_KEY: LocalizedText = LocalizedText::new("Auth Key", "Auth Key");
pub(crate) const TAILSCALE_GET_KEY: LocalizedText = LocalizedText::new("Get Key", "获取 Key");
pub(crate) const TAILSCALE_AUTH_KEY_PLACEHOLDER: LocalizedText = LocalizedText::new(
    "tskey-auth-… (leave blank to keep saved key)",
    "输入 tskey-auth-…（已认证时留空可复用现有身份）",
);
pub(crate) const TAILSCALE_AUTH_KEY_SAVED_HINT: LocalizedText = LocalizedText::new(
    "Saved privately in config.jsonc and redacted from logs.",
    "已私有保存在 config.jsonc 中，不会出现在日志里；留空保存则保留当前密钥。",
);
pub(crate) const TAILSCALE_HOSTNAME: LocalizedText = LocalizedText::new("Device name", "设备名称");
pub(crate) const TAILSCALE_HOSTNAME_PLACEHOLDER: LocalizedText =
    LocalizedText::new("Optional (default: manis-mac)", "可选（默认 manis-mac）");
pub(crate) const TAILSCALE_SUBNETS: LocalizedText =
    LocalizedText::new("LAN subnet routes (CIDR)", "内网网段分流（CIDR）");
pub(crate) const TAILSCALE_BUILTIN_ROUTES: LocalizedText = LocalizedText::new(
    "Always routed to Tailscale: 100.64.0.0/10 · fd7a:115c:a1e0::/48 · *.ts.net resolving to Tailscale IPs (public Funnel hosts use normal rules)",
    "开启即自动置顶：100.64.0.0/10 · fd7a:115c:a1e0::/48，以及解析到内网 IP 的 *.ts.net（外部公网 Funnel 仍走正常分流）",
);
pub(crate) const TAILSCALE_SUBNET_PLACEHOLDER: LocalizedText =
    LocalizedText::new("For example: 192.168.1.0/24", "例如：192.168.1.0/24");
pub(crate) const TAILSCALE_SUBNET_ADD: LocalizedText = LocalizedText::new("Add", "添加");
pub(crate) const TAILSCALE_ADVANCED: LocalizedText =
    LocalizedText::new("Advanced settings", "高级设置");
pub(crate) const TAILSCALE_EXIT_NODE: LocalizedText =
    LocalizedText::new("Exit Node (optional)", "使用出口节点（可选）");
pub(crate) const TAILSCALE_EXIT_NODE_PLACEHOLDER: LocalizedText = LocalizedText::new(
    "100.x.y.z or hostname (only affects Tailscale-routed traffic)",
    "填写 100.x.y.z 或节点名（仅对命中 Tailscale 规则的流量生效）",
);
pub(crate) const TAILSCALE_CONTROL_URL: LocalizedText = LocalizedText::new(
    "Custom login server (Control URL)",
    "自定义登录服务器（Control URL）",
);
pub(crate) const TAILSCALE_CONTROL_URL_PLACEHOLDER: LocalizedText = LocalizedText::new(
    "Leave blank for official Tailscale (or enter Headscale URL)",
    "默认留空使用官方服务；自建 Headscale 时填写 https://…",
);
pub(crate) const TAILSCALE_SAVE_APPLY: LocalizedText =
    LocalizedText::new("Save & apply", "保存并应用");
pub(crate) const TAILSCALE_SAVE_CONNECT: LocalizedText =
    LocalizedText::new("Save & connect", "保存并连接");
pub(crate) const TAILSCALE_RESET_DEVICE: LocalizedText =
    LocalizedText::new("Reset device state", "重置设备状态 / 退出登录");
pub(crate) const TAILSCALE_RESET_CONFIRM: LocalizedText =
    LocalizedText::new("Confirm reset", "确认重置");
pub(crate) const TAILSCALE_RESET_WARNING: LocalizedText = LocalizedText::new(
    "Deletes local tailscaled.state and re-authenticates on next start.",
    "将清除本地 tailscaled.state，仅在更换账号、自建 Headscale 或修复认证时使用。",
);
pub(crate) const TAILSCALE_APPLYING: LocalizedText =
    LocalizedText::new("Applying Tailscale settings", "正在应用 Tailscale 设置");
pub(crate) const TAILSCALE_SAVED: LocalizedText =
    LocalizedText::new("Tailscale settings saved", "Tailscale 设置已保存");
pub(crate) const TAILSCALE_CONNECTED_TOAST: LocalizedText =
    LocalizedText::new("Tailscale enabled", "已开启内置 Tailscale");
pub(crate) const TAILSCALE_DISABLED_TOAST: LocalizedText =
    LocalizedText::new("Tailscale disabled", "已关闭内置 Tailscale");
pub(crate) const TAILSCALE_SAVE_FAILED: LocalizedText = LocalizedText::new(
    "Tailscale settings could not be saved (ensure Mihomo core is up to date)",
    "无法应用 Tailscale 设置（请确认 Mihomo 内核已更新至支持版本）",
);
pub(crate) const TAILSCALE_RESET_SUCCEEDED: LocalizedText = LocalizedText::new(
    "Tailscale device state cleared; re-authenticating",
    "Tailscale 设备状态已重置，正在重新认证",
);
pub(crate) const TAILSCALE_RESET_FAILED: LocalizedText = LocalizedText::new(
    "Tailscale device state could not be cleared",
    "无法重置 Tailscale 设备状态",
);
pub(crate) const TAILSCALE_INVALID_CIDR: LocalizedText = LocalizedText::new(
    "Enter a valid IPv4 or IPv6 CIDR (for example 192.168.1.0/24).",
    "请输入有效的 IPv4 或 IPv6 CIDR（例如 192.168.1.0/24）。",
);
pub(crate) const TAILSCALE_DUPLICATE_CIDR: LocalizedText = LocalizedText::new(
    "This subnet CIDR is already covered.",
    "该子网 CIDR 已在列表中或已默认包含。",
);
pub(crate) const TAILSCALE_TOO_MANY_SUBNETS: LocalizedText = LocalizedText::new(
    "At most 32 subnet CIDRs can be configured.",
    "最多可配置 32 条内网子网 CIDR。",
);
pub(crate) const TAILSCALE_INVALID_HOSTNAME: LocalizedText = LocalizedText::new(
    "Hostname must use letters, digits, or hyphens (1–63 characters).",
    "设备名仅支持字母、数字与短横线（1–63 字符，不能以短横线开头或结尾）。",
);
pub(crate) const TAILSCALE_INVALID_AUTH_KEY: LocalizedText = LocalizedText::new(
    "Auth Key cannot contain spaces or control characters.",
    "Auth Key 不能包含空格或控制字符。",
);
pub(crate) const TAILSCALE_INVALID_EXIT_NODE: LocalizedText = LocalizedText::new(
    "Exit Node cannot contain commas or spaces.",
    "出口节点不能包含逗号或空格。",
);
pub(crate) const TAILSCALE_INVALID_CONTROL_URL: LocalizedText = LocalizedText::new(
    "Control URL must start with https:// or http:// and contain a valid host.",
    "自定义登录服务器须为有效的 https:// 或 http:// 地址。",
);
pub(crate) const TAILSCALE_STORE_UNAVAILABLE: LocalizedText = LocalizedText::new(
    "Tailscale settings could not be saved because the data directory is unavailable",
    "数据目录不可用，无法保存 Tailscale 设置",
);
pub(crate) const FALLBACK_SUBTITLE: LocalizedText = LocalizedText::new(
    "Traffic that matched no rule above",
    "未命中以上规则的其余流量",
);
pub(crate) const CHANGE_FINAL_FALLBACK_TARGET: LocalizedText = LocalizedText::new(
    "Change target for FINAL fallback rule",
    "更改 FINAL 兜底规则目标策略",
);
pub(crate) const DEFAULT_GLOBAL_NODE: LocalizedText =
    LocalizedText::new("Default global node", "跟随当前全局出口节点");
pub(crate) const FINAL_DEFAULT_FALLBACK: LocalizedText =
    LocalizedText::new("FINAL · default fallback", "FINAL · 默认兜底");
pub(crate) const FALLBACK_RULE_UPDATED: LocalizedText =
    LocalizedText::new("Fallback rule updated", "兜底规则已更新");
pub(crate) const PRIORITY_PIPELINE_HEADER: LocalizedText = LocalizedText::new(
    "Priority pipeline · evaluated top to bottom",
    "优先级管道（自上而下匹配）",
);
