package dev.manis.app.ui

import androidx.compose.foundation.background
import androidx.compose.foundation.clickable
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.PaddingValues
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.Spacer
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.lazy.LazyColumn
import androidx.compose.foundation.lazy.items
import androidx.compose.foundation.shape.CircleShape
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.material3.Icon
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.rememberCoroutineScope
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.clip
import androidx.compose.ui.platform.LocalContext
import androidx.compose.ui.res.painterResource
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.ui.unit.dp
import dev.manis.app.R
import dev.manis.app.core.ManisServiceClient
import dev.manis.app.core.ServiceManualRuleCondition
import dev.manis.app.core.ServiceSnapshotModel
import kotlinx.coroutines.launch

private val MANUAL_RULE_CONDITION_KINDS = listOf(
    "DOMAIN-SUFFIX",
    "DOMAIN",
    "DOMAIN-KEYWORD",
    "IP-CIDR",
    "IP6-CIDR",
    "GEOIP",
    "PROCESS-NAME",
    "DST-PORT",
)

/**
 * Flow Lens (`流向拓扑`) view inside `RulesWorkspace`:
 * interactive 3-column Cubic Bézier `01 分流规则 -> 02 策略组 -> 03 激活出口` topology workbench.
 */
@Composable
internal fun RulesFlowLensPane(
    snapshot: ServiceSnapshotModel,
    blockOrder: List<String>,
    onMessage: (String) -> Unit = {},
    modifier: Modifier = Modifier,
) {
    RulesTopologyPane(
        snapshot = snapshot,
        blockOrder = blockOrder,
        onMessage = onMessage,
        modifier = modifier,
    )
}

/**
 * Unified Manual Rule builder supporting 1 to 4 `AND`-combined conditions (single rules like
 * `DOMAIN-SUFFIX,openai.com` as well as compound `AND` rules), persisted via `ManisServiceClient`.
 */
@Composable
internal fun ManualRuleBuilderSheet(
    policyOptions: List<String>,
    initialKind: String = "DOMAIN-SUFFIX",
    initialValue: String = "",
    initialTarget: String? = null,
    onDismiss: () -> Unit,
    onSaved: (String) -> Unit,
) {
    val colors = LocalManisColors.current
    val context = LocalContext.current
    val scope = rememberCoroutineScope()
    var conditions by remember {
        mutableStateOf(
            listOf(
                ServiceManualRuleCondition(
                    kind = initialKind.takeIf { it in MANUAL_RULE_CONDITION_KINDS } ?: "DOMAIN-SUFFIX",
                    parameter = initialValue,
                ),
            ),
        )
    }
    var target by remember(policyOptions, initialTarget) {
        mutableStateOf(
            initialTarget?.takeIf { it in policyOptions }
                ?: policyOptions.firstOrNull()
                ?: "DIRECT",
        )
    }
    var saving by remember { mutableStateOf(false) }
    var error by remember { mutableStateOf<String?>(null) }

    fun save() {
        val valid = conditions.filter { it.parameter.isNotBlank() }
        if (valid.isEmpty()) {
            error = tr("请至少填写一条有效匹配条件", "Enter at least one valid condition")
            return
        }
        saving = true
        error = null
        scope.launch {
            val res = ManisServiceClient.upsertManualRule(
                index = null,
                conditions = valid,
                target = target,
                enabled = true,
            )
            saving = false
            if (res.ok) {
                reloadVpnIfActive(context)
                onSaved(tr("手动规则已保存", "Manual rule saved"))
            } else {
                error = res.errorMessage ?: tr("保存规则失败", "Failed to save rule")
            }
        }
    }

    EditorSheet(
        title = tr("添加手动规则", "Add Manual Rule"),
        subtitle = tr("支持单条条件或 2–4 条 AND 复合条件，保存后写入 config.jsonc", "Single rule or 2–4 AND conditions saved to config.jsonc"),
        onDismiss = onDismiss,
        footer = {
            Spacer(Modifier.weight(1f))
            ManisButton(tr("取消", "Cancel"), enabled = !saving, onClick = onDismiss)
            ManisButton(
                if (saving) tr("保存中…", "Saving…") else tr("保存", "Save"),
                primary = true,
                enabled = !saving,
                onClick = ::save,
            )
        },
    ) {
        conditions.forEachIndexed { idx, cond ->
            ManisCard {
                Row(
                    modifier = Modifier.fillMaxWidth(),
                    verticalAlignment = Alignment.CenterVertically,
                    horizontalArrangement = Arrangement.SpaceBetween,
                ) {
                    Text(
                        if (idx == 0) tr("条件 1", "Condition 1") else tr("AND 条件 ${idx + 1}", "AND Condition ${idx + 1}"),
                        style = ManisType.metadata.copy(fontWeight = FontWeight.SemiBold),
                        color = colors.actionPrimary,
                    )
                    if (conditions.size > 1) {
                        Text(
                            tr("移除", "Remove"),
                            style = ManisType.metadata,
                            color = colors.statusError,
                            modifier = Modifier.clickable {
                                conditions = conditions.filterIndexed { i, _ -> i != idx }
                            },
                        )
                    }
                }
                ManisSelect(
                    label = tr("匹配类型", "Match Kind"),
                    options = MANUAL_RULE_CONDITION_KINDS,
                    selected = cond.kind,
                    onSelect = { nextKind ->
                        conditions = conditions.mapIndexed { i, item ->
                            if (i == idx) item.copy(kind = nextKind) else item
                        }
                    },
                )
                ManisTextField(
                    value = cond.parameter,
                    onValueChange = { nextParam ->
                        error = null
                        conditions = conditions.mapIndexed { i, item ->
                            if (i == idx) item.copy(parameter = nextParam) else item
                        }
                    },
                    placeholder = when (cond.kind) {
                        "PROCESS-NAME" -> "chrome / com.openai.chatgpt"
                        "DST-PORT" -> "443"
                        "IP-CIDR" -> "10.0.0.0/8"
                        "GEOIP" -> "CN"
                        else -> "openai.com"
                    },
                )
            }
        }
        if (conditions.size < 4) {
            ManisButton(
                tr("+ 添加 AND 条件", "+ Add AND Condition"),
                modifier = Modifier.fillMaxWidth(),
                onClick = {
                    conditions = conditions + ServiceManualRuleCondition("PROCESS-NAME", "")
                },
            )
        }
        ManisSelect(
            label = tr("目标策略", "Target Policy"),
            options = policyOptions,
            selected = target,
            display = { displayProxyName(it) ?: it },
            onSelect = { target = it },
        )
        error?.let { Text(it, style = ManisType.metadata, color = colors.statusError) }
    }
}
