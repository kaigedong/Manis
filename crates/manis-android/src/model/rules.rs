use manis_profile::{
    MANIS_GLOBAL_GROUP_NAME, Name, PolicyRef, Profile, QxRuleList, Rule, StructuredRuleError,
    normalize_remote_rule_content, parse_structured_rule_entry, resolve_policy_ref,
};

use super::{MANUAL_BLOCK_KEY, MobileConfig, MobileRemoteRuleSource, MobileRule, MobileRuleGroup};

pub(super) fn compile_rules(
    config: &MobileConfig,
    group_names: &[String],
    warnings: &mut Vec<String>,
) -> Result<Vec<Rule>, String> {
    if config.rule_entries.is_empty() && config.remote_rule_sources.is_empty() {
        return compile_qx_rules(&config.rules, group_names, warnings);
    }
    let blocks = plan_rule_blocks(config, group_names, warnings)?;
    let mut rules = Vec::new();
    for block in blocks {
        match block {
            RuleBlock::Group { policy, entries } => {
                rules.extend(compile_group_block(&entries, &policy, warnings));
            }
            RuleBlock::Remote {
                name,
                policy,
                content,
            } => {
                rules.extend(compile_remote_block(&name, content, &policy, warnings));
            }
            RuleBlock::Manual(entries) => {
                rules.extend(compile_manual_block(&entries, group_names, warnings)?);
            }
        }
    }
    Ok(rules)
}

/// Applies the configured `default_rule_target` when no manual `FINAL` / `MATCH` rule exists.
pub(super) fn apply_default_rule_target(
    profile: &mut Profile,
    default_target: Option<&str>,
    group_names: &[String],
    warnings: &mut Vec<String>,
) {
    if profile
        .rules
        .iter()
        .any(|rule| matches!(rule, Rule::Match { .. }))
    {
        return;
    }
    let Some(target) = default_target
        .map(str::trim)
        .filter(|value| !value.is_empty())
    else {
        return;
    };
    match resolve_policy_ref(target, group_names, MANIS_GLOBAL_GROUP_NAME) {
        Some(policy) => profile.rules.push(Rule::Match { policy }),
        None => warnings.push(format!("默认兜底策略 {target} 不存在，已改走全局组")),
    }
}

/// One ordered block of the compiled rule list.
enum RuleBlock<'a> {
    Group {
        policy: PolicyRef,
        entries: Vec<(usize, &'a MobileRule)>,
    },
    Remote {
        name: String,
        policy: PolicyRef,
        content: &'a str,
    },
    Manual(Vec<(usize, &'a MobileRule)>),
}

struct PlannedRemote<'a> {
    id: String,
    name: String,
    policy: PolicyRef,
    content: &'a str,
}

/// A group that passed validation and can own rules.
struct PlannedGroup {
    id: String,
    name: String,
    policy: PolicyRef,
}

/// Where one rule row belongs, decided before any rule is converted.
enum RuleOwner {
    /// Index into the planned group blocks.
    Group(usize),
    /// The named group exists but is turned off, so its rules are off with it.
    DisabledGroup,
    /// No group names this row, or it names one that does not exist.
    Manual,
}

/// Sorts enabled local rule groups, remote rule sources, and manual rules into the unified
/// priority order defined by `rule_group_order` (defaulting to local groups -> remote -> manual).
fn plan_rule_blocks<'a>(
    config: &'a MobileConfig,
    group_names: &[String],
    warnings: &mut Vec<String>,
) -> Result<Vec<RuleBlock<'a>>, String> {
    let (planned, disabled) = plan_local_groups(&config.rule_groups, group_names, warnings)?;
    let remotes = plan_remote_sources(&config.remote_rule_sources, group_names, warnings)?;

    let mut collected: Vec<Vec<(usize, &MobileRule)>> = vec![Vec::new(); planned.len()];
    let mut manual: Vec<(usize, &MobileRule)> = Vec::new();
    for (index, entry) in config.rule_entries.iter().enumerate() {
        if !entry.enabled {
            continue;
        }
        match rule_owner(entry, &planned, &disabled) {
            RuleOwner::Group(owner) => {
                if is_final_rule(entry) {
                    warnings.push(format!("规则组 {} 内的最终规则已忽略", planned[owner].name));
                } else {
                    collected[owner].push((index, entry));
                }
            }
            RuleOwner::DisabledGroup => {}
            RuleOwner::Manual => manual.push((index, entry)),
        }
    }

    let mut keyed: Vec<(String, Option<RuleBlock<'a>>)> =
        Vec::with_capacity(planned.len() + remotes.len() + 1);
    for (group, group_entries) in planned.into_iter().zip(collected) {
        keyed.push((
            group.id,
            Some(RuleBlock::Group {
                policy: group.policy,
                entries: group_entries,
            }),
        ));
    }
    for remote in remotes {
        keyed.push((
            remote.id,
            Some(RuleBlock::Remote {
                name: remote.name,
                policy: remote.policy,
                content: remote.content,
            }),
        ));
    }
    keyed.push((MANUAL_BLOCK_KEY.to_owned(), Some(RuleBlock::Manual(manual))));

    Ok(order_rule_blocks(&config.rule_group_order, keyed))
}

fn plan_local_groups(
    rule_groups: &[MobileRuleGroup],
    group_names: &[String],
    warnings: &mut Vec<String>,
) -> Result<(Vec<PlannedGroup>, Vec<String>), String> {
    let mut planned: Vec<PlannedGroup> = Vec::new();
    let mut disabled: Vec<String> = Vec::new();
    for (position, group) in rule_groups.iter().enumerate() {
        let name = group.name.trim();
        let policy = group.policy.trim();
        let id = group.id.trim();
        if name.is_empty() || id.is_empty() || policy.is_empty() {
            warnings.push(format!(
                "规则组 {}：名称、ID 或策略为空，已忽略",
                position + 1
            ));
            continue;
        }
        if !group.enabled {
            disabled.push(id.to_owned());
            continue;
        }
        if planned.iter().any(|existing| existing.name == name) {
            warnings.push(format!("规则组 {name}：名称重复，规则仍按 ID 生效"));
        }
        let policy = resolve_or_global(
            policy,
            &format!("规则组 {name}"),
            group_names,
            MANIS_GLOBAL_GROUP_NAME,
            warnings,
        )?;
        planned.push(PlannedGroup {
            id: id.to_owned(),
            name: name.to_owned(),
            policy,
        });
    }
    Ok((planned, disabled))
}

fn plan_remote_sources<'a>(
    sources: &'a [MobileRemoteRuleSource],
    group_names: &[String],
    warnings: &mut Vec<String>,
) -> Result<Vec<PlannedRemote<'a>>, String> {
    let mut remotes: Vec<PlannedRemote<'a>> = Vec::new();
    for (position, source) in sources.iter().enumerate() {
        if !source.enabled {
            continue;
        }
        let id = source.id.trim();
        let name = if source.name.trim().is_empty() {
            format!("远程规则集 {}", position + 1)
        } else {
            source.name.trim().to_owned()
        };
        if id.is_empty() {
            warnings.push(format!("{name}：ID 为空，已忽略"));
            continue;
        }
        let target = if source.target.trim().is_empty() {
            MANIS_GLOBAL_GROUP_NAME
        } else {
            source.target.trim()
        };
        let policy = resolve_or_global(
            target,
            &name,
            group_names,
            MANIS_GLOBAL_GROUP_NAME,
            warnings,
        )?;
        remotes.push(PlannedRemote {
            id: id.to_owned(),
            name,
            policy,
            content: source.content.as_str(),
        });
    }
    Ok(remotes)
}

fn order_rule_blocks<'a>(
    order: &[String],
    mut keyed: Vec<(String, Option<RuleBlock<'a>>)>,
) -> Vec<RuleBlock<'a>> {
    let mut blocks = Vec::with_capacity(keyed.len());
    for key in order {
        let key = key.trim();
        if let Some((_, slot)) = keyed
            .iter_mut()
            .find(|(id, slot)| slot.is_some() && id == key)
            && let Some(block) = slot.take()
        {
            blocks.push(block);
        }
    }
    for (_, slot) in keyed {
        if let Some(block) = slot {
            blocks.push(block);
        }
    }
    blocks
}

fn resolve_or_global(
    raw_policy: &str,
    label: &str,
    group_names: &[String],
    global: &str,
    warnings: &mut Vec<String>,
) -> Result<PolicyRef, String> {
    if let Some(policy) = resolve_policy_ref(raw_policy, group_names, global) {
        return Ok(policy);
    }
    warnings.push(format!("{label}：策略 {raw_policy} 不存在，已改走全局组"));
    Name::parse(global)
        .map(PolicyRef::Group)
        .map_err(|error| format!("全局组名称无效：{error}"))
}

fn compile_remote_block(
    source_name: &str,
    content: &str,
    policy: &PolicyRef,
    warnings: &mut Vec<String>,
) -> Vec<Rule> {
    if content.trim().is_empty() {
        return Vec::new();
    }
    let normalized = normalize_remote_rule_content(content);
    let parsed = QxRuleList::parse(&normalized);
    if !parsed.diagnostics.is_empty() && parsed.rules.is_empty() {
        warnings.push(format!(
            "{source_name}：未解析到有效规则（{} 行跳过）",
            parsed.diagnostics.len()
        ));
    }
    parsed
        .to_profile_rules(|_| Some(policy.clone()))
        .unwrap_or_default()
}

fn rule_owner(entry: &MobileRule, planned: &[PlannedGroup], disabled: &[String]) -> RuleOwner {
    let Some(id) = entry
        .group_id
        .as_deref()
        .map(str::trim)
        .filter(|id| !id.is_empty())
    else {
        return RuleOwner::Manual;
    };
    if let Some(owner) = planned.iter().position(|group| group.id == id) {
        return RuleOwner::Group(owner);
    }
    if disabled.iter().any(|group| group == id) {
        return RuleOwner::DisabledGroup;
    }
    RuleOwner::Manual
}

fn is_final_rule(entry: &MobileRule) -> bool {
    let kind = entry.kind.trim();
    kind.eq_ignore_ascii_case("FINAL") || kind.eq_ignore_ascii_case("MATCH")
}

/// Compiles a group block, pinning every rule to the group's one policy.
fn compile_group_block(
    entries: &[(usize, &MobileRule)],
    policy: &PolicyRef,
    warnings: &mut Vec<String>,
) -> Vec<Rule> {
    entries
        .iter()
        .filter_map(|(index, entry)| rule_from_entry(entry, index + 1, policy.clone(), warnings))
        .collect()
}

/// Compiles the manual block, where each rule keeps its own policy and the final rule anchors.
fn compile_manual_block(
    entries: &[(usize, &MobileRule)],
    group_names: &[String],
    warnings: &mut Vec<String>,
) -> Result<Vec<Rule>, String> {
    let mut rules = Vec::new();
    let mut final_seen = false;
    for (index, entry) in entries {
        let number = index + 1;
        let policy = resolve_or_global(
            &entry.policy,
            &format!("规则 {number}"),
            group_names,
            MANIS_GLOBAL_GROUP_NAME,
            warnings,
        )?;
        if is_final_rule(entry) {
            if final_seen {
                warnings.push(format!("规则 {number}：最终规则重复，已忽略"));
                continue;
            }
            final_seen = true;
            rules.push(Rule::Match { policy });
            continue;
        }
        if final_seen {
            warnings.push(format!("规则 {number}：位于最终规则之后，永远不会生效"));
        }
        if let Some(rule) = rule_from_entry(entry, number, policy, warnings) {
            rules.push(rule);
        }
    }
    Ok(rules)
}

/// Converts one enabled rule row with its policy already resolved.
///
/// Group and manual rules share this so both accept exactly the same kinds. Returns `None`
/// after pushing a warning for a row that cannot become a rule.
fn rule_from_entry(
    entry: &MobileRule,
    number: usize,
    policy: PolicyRef,
    warnings: &mut Vec<String>,
) -> Option<Rule> {
    match parse_structured_rule_entry(&entry.kind, &entry.value, policy) {
        Ok(rule) => Some(rule),
        Err(StructuredRuleError::InvalidValue) => {
            warnings.push(format!("规则 {number}：匹配内容无效，已忽略"));
            None
        }
        Err(StructuredRuleError::InvalidCidr) => {
            warnings.push(format!("规则 {number}：CIDR 格式无效，已忽略"));
            None
        }
        Err(StructuredRuleError::InvalidCountryCode) => {
            warnings.push(format!("规则 {number}：国家代码无效，已忽略"));
            None
        }
        Err(StructuredRuleError::InvalidAsn) => {
            warnings.push(format!("规则 {number}：ASN 无效，已忽略"));
            None
        }
        Err(StructuredRuleError::InvalidPort) => {
            warnings.push(format!("规则 {number}：端口无效，已忽略"));
            None
        }
        Err(StructuredRuleError::InvalidProcessPath) => {
            warnings.push(format!("规则 {number}：进程路径缺少路径分隔符，已忽略"));
            None
        }
        Err(StructuredRuleError::UnsupportedKind(kind)) => {
            warnings.push(format!("规则 {number}：不支持的类型 {kind}"));
            None
        }
    }
}

/// Legacy path for workspaces written before the structured editor.
fn compile_qx_rules(
    source: &str,
    group_names: &[String],
    warnings: &mut Vec<String>,
) -> Result<Vec<Rule>, String> {
    if source.trim().is_empty() {
        return Ok(Vec::new());
    }
    let parsed = QxRuleList::parse(source);
    for diagnostic in &parsed.diagnostics {
        warnings.push(format!(
            "规则第 {} 行：{}",
            diagnostic.line_number, diagnostic.detail
        ));
    }
    parsed
        .to_profile_rules(|policy| {
            let raw = policy.as_str();
            if let Some(policy) = resolve_policy_ref(raw, group_names, MANIS_GLOBAL_GROUP_NAME) {
                return Some(policy);
            }
            warnings.push(format!("规则策略 {raw} 不存在，已改走全局组"));
            Name::parse(MANIS_GLOBAL_GROUP_NAME)
                .ok()
                .map(PolicyRef::Group)
        })
        .map_err(|error| format!("规则解析失败：{error}"))
}
