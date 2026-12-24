use crate::localization::Language;

#[must_use]
pub fn unknown_target_port(language: Language, port: &str) -> String {
    match language {
        Language::English => format!("Unknown target · port {port}"),
        Language::SimplifiedChinese => format!("未知目标 · 端口 {port}"),
    }
}

#[must_use]
pub const fn table_headers(
    language: Language,
) -> (&'static str, &'static str, &'static str, &'static str) {
    match language {
        Language::SimplifiedChinese => ("目标 / 进程", "命中规则", "出口", "流量"),
        Language::English => ("TARGET / PROCESS", "RULE", "EXIT", "TRAFFIC"),
    }
}

#[must_use]
pub fn rule_kind_label(language: Language, compact: &str) -> Option<&'static str> {
    Some(match (language, compact) {
        (Language::SimplifiedChinese, "domain" | "domainsuffix") => "域名",
        (Language::SimplifiedChinese, "domainkeyword") => "关键词",
        (Language::SimplifiedChinese, "domainregex") => "正则",
        (Language::SimplifiedChinese, "processname") => "进程",
        (Language::SimplifiedChinese, "processpath") => "路径",
        (Language::SimplifiedChinese, "geoip") => "地区",
        (Language::SimplifiedChinese, "geosite" | "ruleset") => "规则集",
        (Language::SimplifiedChinese | Language::English, "ipcidr" | "ipcidr6" | "srcipcidr") => {
            "IP"
        }
        (Language::SimplifiedChinese, "match") => "兜底",
        (Language::English, "domain" | "domainsuffix") => "Domain",
        (Language::English, "domainkeyword") => "Keyword",
        (Language::English, "domainregex") => "Regex",
        (Language::English, "processname") => "Process",
        (Language::English, "processpath") => "Path",
        (Language::English, "geoip") => "GeoIP",
        (Language::English, "geosite") => "GeoSite",
        (Language::English, "ruleset") => "RuleSet",
        (Language::English, "match") => "Match",
        _ => return None,
    })
}

#[must_use]
pub const fn trend_title(
    language: Language,
    hourly_granularity: bool,
    is_billing_cycle: bool,
) -> &'static str {
    match (language, hourly_granularity, is_billing_cycle) {
        (Language::SimplifiedChinese, _, true) => "本账期每日流量",
        (Language::English, _, true) => "Billing Cycle Daily Traffic",
        (Language::SimplifiedChinese, true, false) => "按小时流量趋势",
        (Language::SimplifiedChinese, false, false) => "按天流量趋势",
        (Language::English, true, false) => "Hourly Traffic Trend",
        (Language::English, false, false) => "Daily Traffic Trend",
    }
}

#[must_use]
pub fn billing_cycle_label(
    language: Language,
    reset_day: u8,
    start_month: u32,
    start_dom: u32,
) -> String {
    match language {
        Language::SimplifiedChinese => {
            format!("每月 {reset_day} 日重置 · {start_month:02}-{start_dom:02} 起")
        }
        Language::English => {
            format!("Resets day {reset_day} · since {start_month:02}-{start_dom:02}")
        }
    }
}

#[must_use]
pub const fn direct_hidden_empty_copy(
    language: Language,
    legacy_dimension: bool,
) -> (&'static str, &'static str) {
    if legacy_dimension {
        match language {
            Language::SimplifiedChinese => (
                "暂无分离后的代理维度数据",
                "隐藏直连后，按规则与按域名仅统计新采集的代理流量；历史数据可开启「显示直连」查看。",
            ),
            Language::English => (
                "No separated proxy rows yet",
                "Rule and domain proxy-only rows populate for newly collected traffic. Enable Show Direct to inspect earlier history.",
            ),
        }
    } else {
        match language {
            Language::SimplifiedChinese => (
                "当前时段仅有直连流量",
                "已隐藏直连流量，因此该时间范围内暂无代理记录。可开启「显示直连」查看全部流量。",
            ),
            Language::English => (
                "Only direct traffic in this window",
                "Direct traffic is hidden and no proxied traffic was recorded here. Enable Show Direct to view all traffic.",
            ),
        }
    }
}

#[must_use]
pub fn share_label(language: Language, share_percent: &str) -> String {
    match language {
        Language::SimplifiedChinese => format!("占比 {share_percent}"),
        Language::English => format!("{share_percent} share"),
    }
}

#[must_use]
pub fn of_total_label(language: Language, total_formatted: &str) -> String {
    match language {
        Language::SimplifiedChinese => format!("全量总计 {total_formatted}"),
        Language::English => format!("of {total_formatted} total"),
    }
}

#[must_use]
pub fn direct_kpi_copy(
    language: Language,
    show_direct: bool,
    share_percent: &str,
) -> (&'static str, &'static str, String) {
    let tooltip = match (language, show_direct) {
        (Language::SimplifiedChinese, true) => "点击隐藏直连流量，仅展示代理流量",
        (Language::SimplifiedChinese, false) => "已隐藏直连流量，点击恢复显示",
        (Language::English, true) => "Click to hide direct traffic and focus on proxied traffic",
        (Language::English, false) => "Direct traffic hidden — click to show again",
    };
    let label = match (language, show_direct) {
        (Language::SimplifiedChinese, true) => "直连流量",
        (Language::SimplifiedChinese, false) => "直连流量 · 已隐藏",
        (Language::English, true) => "Direct",
        (Language::English, false) => "Direct · Hidden",
    };
    let sub = match (language, show_direct) {
        (Language::SimplifiedChinese, true) => format!("占比 {share_percent}"),
        (Language::SimplifiedChinese, false) => format!("占比 {share_percent} · 点击显示"),
        (Language::English, true) => format!("{share_percent} share"),
        (Language::English, false) => format!("{share_percent} · Click to show"),
    };
    (label, tooltip, sub)
}

#[must_use]
pub fn attribution_tooltip(
    language: Language,
    unattr_formatted: &str,
    attr_percent: &str,
) -> String {
    match language {
        Language::SimplifiedChinese => format!(
            "总流量来自内核精确计数器；短连接/尾包未归因部分：{unattr_formatted}（已归因 {attr_percent}）"
        ),
        Language::English => format!(
            "Totals come from exact kernel counters; short-lived / tail unattributed traffic: {unattr_formatted} ({attr_percent} attributed)"
        ),
    }
}

#[must_use]
pub fn live_rate_sub(language: Language, upload_rate: &str, attr_percent: &str) -> String {
    match language {
        Language::SimplifiedChinese => format!("↑ {upload_rate}/s · 归因 {attr_percent}"),
        Language::English => format!("↑ {upload_rate}/s · {attr_percent} attr"),
    }
}

#[must_use]
pub fn slot_tooltip_proxy_only(
    language: Language,
    title: &str,
    proxy: &str,
    download: &str,
    upload: &str,
    hidden_direct: Option<&str>,
) -> String {
    match (language, hidden_direct) {
        (Language::SimplifiedChinese, Some(direct)) => {
            format!("{title}\n代理 {proxy}（↓ {download} · ↑ {upload}）\n已隐藏直连 {direct}")
        }
        (Language::SimplifiedChinese, None) => {
            format!("{title}\n代理 {proxy}（↓ {download} · ↑ {upload}）")
        }
        (Language::English, Some(direct)) => {
            format!("{title}\nProxy {proxy} (↓ {download} · ↑ {upload})\nHidden direct {direct}")
        }
        (Language::English, None) => {
            format!("{title}\nProxy {proxy} (↓ {download} · ↑ {upload})")
        }
    }
}

#[must_use]
pub fn slot_tooltip_all(
    language: Language,
    title: &str,
    total: &str,
    download: &str,
    upload: &str,
    proxy: &str,
    direct: &str,
) -> String {
    match language {
        Language::SimplifiedChinese => {
            format!(
                "{title}\n总计 {total}（↓ {download} · ↑ {upload}）\n代理 {proxy} · 直连 {direct}"
            )
        }
        Language::English => {
            format!(
                "{title}\nTotal {total} (↓ {download} · ↑ {upload})\nProxy {proxy} · Direct {direct}"
            )
        }
    }
}
