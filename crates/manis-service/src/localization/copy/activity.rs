use crate::localization::LocalizedText;

mod format;
pub use format::*;

pub const LIVE_TRAFFIC_APPEARS_HERE_AS_SOON_AS_THE_KERNEL_REPORTS: LocalizedText =
    LocalizedText::new(
        "Live traffic appears here as soon as the kernel reports a connection.",
        "内核上报新连接后，实时流量会显示在这里。",
    );
pub const NO_MATCHED_RULE: LocalizedText = LocalizedText::new("No matched rule", "未匹配规则");
pub const REFRESH_ACTIVITY_DATA_BY_RECONNECTING_THE_KERNEL: LocalizedText = LocalizedText::new(
    "Refresh activity data by reconnecting the kernel",
    "重新连接内核并刷新网络活动数据",
);
pub const ROUTE_UNAVAILABLE: LocalizedText = LocalizedText::new("Route unavailable", "路由未返回");
pub const TRY_A_TARGET_HOST_PROCESS_NAME_RULE_OR_ROUTE_STAGE: LocalizedText = LocalizedText::new(
    "Try a target host, process name, rule, or route stage.",
    "可以尝试输入目标域名、进程名、规则或路径节点。",
);
pub const UNKNOWN_TARGET: LocalizedText = LocalizedText::new("Unknown target", "未知目标");
pub const DEFAULT_FALLBACK: LocalizedText = LocalizedText::new("Default fallback", "默认兜底");
pub const FILTER_ALL: LocalizedText = LocalizedText::new("All", "全部");
pub const FILTER_PROXY: LocalizedText = LocalizedText::new("Proxy", "代理");
pub const FILTER_DIRECT: LocalizedText = LocalizedText::new("Direct", "直连");
pub const FILTER_REJECT: LocalizedText = LocalizedText::new("Reject", "拦截");
pub const CLICK_TO_CREATE_RULE: LocalizedText = LocalizedText::new(
    "Click to create a routing rule for this connection",
    "点击为该连接创建分流规则",
);
pub const LOCAL_DIRECT: LocalizedText = LocalizedText::new("Local direct", "本地直连");
pub const TAB_LIVE: LocalizedText = LocalizedText::new("Live", "实时连接");
pub const TAB_TRAFFIC: LocalizedText = LocalizedText::new("Traffic", "流量统计");
pub const RANGE_TODAY: LocalizedText = LocalizedText::new("Today", "今日");
pub const RANGE_24H: LocalizedText = LocalizedText::new("24h", "24小时");
pub const RANGE_7D: LocalizedText = LocalizedText::new("7d", "7天");
pub const RANGE_30D: LocalizedText = LocalizedText::new("30d", "30天");
pub const RANGE_CYCLE: LocalizedText = LocalizedText::new("Cycle", "账期");
pub const CLEAR_CONFIRM: LocalizedText = LocalizedText::new("Confirm clear", "确认清空");
pub const CLEAR: LocalizedText = LocalizedText::new("Clear", "清空");
pub const NO_TRAFFIC_IN_WINDOW: LocalizedText = LocalizedText::new(
    "No traffic recorded in this time window",
    "该时间范围内暂无流量记录",
);
pub const CLEAR_SLOT: LocalizedText = LocalizedText::new("Clear slot", "清除时段筛选");
pub const PROXY_ONLY: LocalizedText = LocalizedText::new("Proxy only", "仅显示代理");
pub const CLICK_ROW_FOR_BREAKDOWN: LocalizedText = LocalizedText::new(
    "Click a row for node / app breakdown",
    "点击任意行查看节点 / 程序交叉分布",
);
pub const ENABLE_DOMAIN_STATS: LocalizedText =
    LocalizedText::new("Enable domain stats", "开启域名统计");
pub const DOMAIN_STATS_PAUSED: LocalizedText =
    LocalizedText::new("Domain statistics paused", "域名统计已关闭");
pub const DOMAIN_STATS_PAUSED_BODY: LocalizedText = LocalizedText::new(
    "Only aggregated root domains (e.g. github.com) are stored — never paths or tokens.",
    "开启后仅记录聚合后的根域名（如 github.com），不记录完整路径或参数。",
);
pub const SHOW_DIRECT_TRAFFIC: LocalizedText =
    LocalizedText::new("Show direct traffic", "显示直连流量");
pub const DIM_NODES: LocalizedText = LocalizedText::new("Nodes", "按节点");
pub const DIM_APPS: LocalizedText = LocalizedText::new("Apps", "按程序");
pub const DIM_RULES: LocalizedText = LocalizedText::new("Rules", "按规则");
pub const DIM_DOMAINS: LocalizedText = LocalizedText::new("Domains", "按域名");
pub const APP_BREAKDOWN: LocalizedText = LocalizedText::new("App Breakdown", "程序分布");
pub const NODE_BREAKDOWN: LocalizedText = LocalizedText::new("Node Breakdown", "节点分布");
pub const CLOSE_DRAWER: LocalizedText = LocalizedText::new("Close", "收起");
pub const NO_TRAFFIC_STATS_YET: LocalizedText =
    LocalizedText::new("No traffic statistics yet", "暂无统计数据");
pub const NO_TRAFFIC_STATS_BODY: LocalizedText = LocalizedText::new(
    "Once connected, Manis automatically aggregates traffic by node, app, rule, and domain in the background.",
    "连接代理内核后，系统会在后台自动按小时汇总各节点、程序、规则与域名的流量。",
);
pub const KPI_TOTAL_TRAFFIC: LocalizedText = LocalizedText::new("Total Traffic", "总流量");
pub const KPI_PROXIED_TRAFFIC: LocalizedText = LocalizedText::new("Proxied Traffic", "代理流量");
pub const KPI_PROXIED: LocalizedText = LocalizedText::new("Proxied", "代理流量");
pub const KPI_PROXY_SHARE: LocalizedText = LocalizedText::new("Proxy Share", "代理占比");
pub const KPI_LIVE_RATE: LocalizedText = LocalizedText::new("Live Rate", "实时速率");
pub const TOGGLE_SHOW_DIRECT: LocalizedText = LocalizedText::new("Show Direct", "显示直连");
pub const TOGGLE_SHOW_DIRECT_TIP: LocalizedText = LocalizedText::new(
    "When off, hides direct traffic and rescales trend bars and rankings to proxied traffic (recording continues)",
    "关闭后隐藏直连流量，趋势图与榜单自动按代理流量重新缩放（后台仍完整记录）",
);
pub const TOGGLE_DOMAINS: LocalizedText = LocalizedText::new("Domains", "记录域名");
pub const TOGGLE_DOMAINS_TIP: LocalizedText = LocalizedText::new(
    "Stores only aggregated root domains (e.g. github.com) locally; never paths or tokens",
    "仅在本地记录聚合后的根域名（如 github.com），不保存路径或参数",
);
pub const RANKING_OTHER_DOMAINS: LocalizedText = LocalizedText::new("Other domains", "其他域名");
pub const RANKING_DIRECT: LocalizedText = LocalizedText::new("DIRECT", "直连 (DIRECT)");
pub const RANKING_REJECT: LocalizedText = LocalizedText::new("REJECT", "拦截 (REJECT)");
