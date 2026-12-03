package dev.manis.app.data

import dev.manis.app.core.ConnectionInfo
import dev.manis.app.core.ConnectionsSnapshot
import dev.manis.app.ui.parseMihomoTrafficLog
import dev.manis.app.ui.ruleEntryFromTrafficLog
import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertNotNull
import org.junit.Assert.assertNull
import org.junit.Assert.assertTrue
import org.junit.Test

class AndroidParityTest {

    @Test
    fun effectiveProxyDnsFollowsCustomThenSubscriptionThenDefault() {
        val defaultConfig = MobileConfig()
        val def = effectiveProxyDns(defaultConfig)
        assertEquals(ProxyDnsSourceKind.Default, def.source)
        assertEquals(DEFAULT_PROXY_DNS_SERVERS, def.enabledUrls)

        val subConfig = MobileConfig(
            subscriptions = listOf(
                SubscriptionEntry(
                    name = "NaiU",
                    url = "https://sub.example/a",
                    discoveredDns = listOf(
                        "https://20.247.42.211:36290/dns-query/clash?site=naiu",
                        "https://20.239.241.138:55228/dns-query/clash?site=naiu",
                        "https://4.194.234.50:49762/dns-query/clash?site=naiu",
                    ),
                ),
            ),
        )
        val fromSub = effectiveProxyDns(subConfig)
        assertEquals(ProxyDnsSourceKind.Subscription, fromSub.source)
        assertEquals(3, fromSub.enabledCount)
        assertEquals("NaiU", fromSub.entries.first().origin)

        val customConfig = subConfig.copy(
            proxyDnsEntries = listOf(
                ProxyDnsEntry("https://20.247.42.211:36290/dns-query/clash?site=naiu", enabled = true),
                ProxyDnsEntry("https://20.239.241.138:55228/dns-query/clash?site=naiu", enabled = false),
            ),
        )
        val custom = effectiveProxyDns(customConfig)
        assertEquals(ProxyDnsSourceKind.Custom, custom.source)
        assertEquals(2, custom.entries.size)
        assertEquals(1, custom.enabledCount)
        assertEquals("NaiU", custom.entries.first().origin)
    }

    @Test
    fun proxyDnsValidationAcceptsHttpsAndRejectsPlainOrWhitespace() {
        assertTrue(isValidProxyDnsUrl("https://20.247.42.211:36290/dns-query/clash?site=naiu"))
        assertTrue(isValidProxyDnsUrl("https://dns.google/dns-query"))
        assertFalse(isValidProxyDnsUrl("http://dns.google/dns-query"))
        assertFalse(isValidProxyDnsUrl("https://dns.google/dns query"))
        assertFalse(isValidProxyDnsUrl("not-a-url"))
    }

    @Test
    fun mobileConfigNormalizedRuleBlockOrderMergesLocalRemoteAndManual() {
        val config = MobileConfig(
            ruleGroups = listOf(
                RuleGroupEntry(id = "rg-1", name = "Work", policy = "DIRECT"),
                RuleGroupEntry(id = "rg-2", name = "Media", policy = "AI"),
            ),
            remoteRuleSources = listOf(
                RemoteRuleSourceEntry(
                    id = "qx-ai",
                    name = "AI Rules",
                    url = "https://rules.example/ai.list",
                    target = "AI",
                    ruleCount = 42,
                ),
            ),
            ruleGroupOrder = listOf("qx-ai", MANUAL_RULE_BLOCK_KEY, "rg-1", "stale-id"),
            defaultRuleTarget = "DIRECT",
        )
        assertEquals(
            listOf("qx-ai", MANUAL_RULE_BLOCK_KEY, "rg-1", "rg-2"),
            config.normalizedRuleBlockOrder(),
        )
        assertEquals("DIRECT", config.defaultRuleTarget)
    }

    @Test
    fun configTransferStripJsoncHandlesCommentsStringsAndTrailingCommas() {
        val desktopJsonc = """
            // Exported from Desktop Manis
            {
              "format": "manis-config-v1",
              "url": "https://example.invalid/sub // not a comment",
              /* Custom proxy DNS state */
              "groups": [
                { "name": "AI", },
              ],
            }
        """.trimIndent()

        val stripped = ConfigTransfer.stripJsonc(desktopJsonc)
        assertFalse(stripped.contains("Exported from Desktop"))
        assertFalse(stripped.contains("Custom proxy DNS"))
        assertTrue(stripped.contains("https://example.invalid/sub // not a comment"))
        assertFalse(stripped.contains(",\n  ]"))
        assertFalse(stripped.contains(",\n}"))
    }

    @Test
    fun remoteRuleCacheParsesQxAndClashPayloadFormats() {
        val mixed = """
            # comment
            HOST-SUFFIX,openai.com,AI
            DOMAIN,claude.ai,AI
            payload:
              - '+.anthropic.com'
              - 'IP-CIDR,1.1.1.0/24,no-resolve'
              - '2001:db8::/32'
            FINAL,DIRECT
        """.trimIndent()
        val parsed = RemoteRuleCache.parseRules(mixed)
        assertEquals(5, parsed.size)
        assertEquals(ParsedRemoteRule("DOMAIN-SUFFIX", "openai.com"), parsed[0])
        assertEquals(ParsedRemoteRule("DOMAIN", "claude.ai"), parsed[1])
        assertEquals(ParsedRemoteRule("DOMAIN-SUFFIX", "anthropic.com"), parsed[2])
        assertEquals(ParsedRemoteRule("IP-CIDR", "1.1.1.0/24"), parsed[3])
        assertEquals(ParsedRemoteRule("IP6-CIDR", "2001:db8::/32"), parsed[4])
    }

    @Test
    fun subscriptionUserInfoHeaderParsesQuotaAndExpiry() {
        val info = SubscriptionCache.parseUserInfo(
            "upload=1048576; download=2097152; total=10737418240; expire=1799999999",
        )
        assertNotNull(info)
        assertEquals(1048576L, info!!.upload)
        assertEquals(2097152L, info.download)
        assertEquals(10737418240L, info.total)
        assertEquals(1799999999L, info.expire)
        assertNull(SubscriptionCache.parseUserInfo(""))
    }

    @Test
    fun trafficStoreRecordsDeltasAndFiltersDirectTraffic() {
        TrafficStore.resetSession()
        val now = System.currentTimeMillis()
        TrafficStore.record(
            ConnectionsSnapshot(
                uploadTotal = 300,
                downloadTotal = 1500,
                connections = listOf(
                    ConnectionInfo(
                        id = "proxy-1",
                        host = "api.openai.com",
                        rule = "DomainSuffix",
                        rulePayload = "openai.com",
                        chains = listOf("US 01", "AI Platforms"),
                        upload = 100,
                        download = 1000,
                    ),
                    ConnectionInfo(
                        id = "direct-1",
                        host = "cn.example.com",
                        rule = "GeoIP",
                        rulePayload = "CN",
                        chains = listOf("DIRECT"),
                        upload = 200,
                        download = 500,
                    ),
                ),
            ),
            nowMillis = now,
        )

        val withDirect = TrafficStore.query(TrafficRange.Last15m, TrafficGroupBy.Domain, showDirect = true, nowMillis = now)
        val proxyOnly = TrafficStore.query(TrafficRange.Last15m, TrafficGroupBy.Domain, showDirect = false, nowMillis = now)
        assertTrue(withDirect.rankings.any { it.label == "cn.example.com" && it.direct })
        assertFalse(proxyOnly.rankings.any { it.label == "cn.example.com" })
        assertTrue(proxyOnly.rankings.any { it.label == "api.openai.com" && !it.direct })
    }

    @Test
    fun mihomoTrafficLogParserExtractsRouteAndBuildsRuleDraft() {
        val line = "[TCP] 172.19.0.1:51702(chrome) --> daily-cloudcode-pa.googleapis.com:443 match DomainSuffix(googleapis.com) using AI Platforms[US 01]"
        val parsed = parseMihomoTrafficLog(line)
        assertNotNull(parsed)
        assertEquals("TCP", parsed!!.protocol)
        assertEquals("chrome", parsed.process)
        assertEquals("daily-cloudcode-pa.googleapis.com", parsed.targetHost)
        assertEquals("443", parsed.targetPort)
        assertEquals("DomainSuffix", parsed.ruleKind)
        assertEquals("googleapis.com", parsed.rulePayload)
        assertEquals("AI Platforms", parsed.group)
        assertEquals("US 01", parsed.exit)

        val draft = ruleEntryFromTrafficLog(parsed, listOf("AI Platforms", "DIRECT"))
        assertEquals("DOMAIN-SUFFIX", draft.kind)
        assertEquals("daily-cloudcode-pa.googleapis.com", draft.value)
        assertEquals("AI Platforms", draft.policy)
    }
}
