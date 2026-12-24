package dev.manis.app.data

import dev.manis.app.core.ManisServiceClient
import dev.manis.app.core.ManisServiceWireParser
import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertNotNull
import org.junit.Assert.assertTrue
import org.junit.Test

class ManisV3ParityTest {

    @Test
    fun perAppVpnFilterAlwaysPreventsSelfRoutingLoop() {
        val selfPkg = "dev.manis.app"

        val all = resolvePerAppVpnFilter(PerAppVpnConfig(PerAppVpnMode.All), selfPkg)
        assertTrue(all.allowedPackages.isEmpty())
        assertEquals(listOf(selfPkg), all.disallowedPackages)

        val excluded = resolvePerAppVpnFilter(
            PerAppVpnConfig(PerAppVpnMode.Exclude, setOf("com.bank.app", "com.chat.app")),
            selfPkg,
        )
        assertTrue(excluded.allowedPackages.isEmpty())
        assertEquals(listOf(selfPkg, "com.bank.app", "com.chat.app"), excluded.disallowedPackages)

        val included = resolvePerAppVpnFilter(
            PerAppVpnConfig(PerAppVpnMode.Include, setOf(selfPkg, "com.openai.chatgpt")),
            selfPkg,
        )
        assertEquals(listOf("com.openai.chatgpt"), included.allowedPackages)
        assertTrue(included.disallowedPackages.isEmpty())

        // Include mode with only selfPackage fails safe to disallowing self only.
        val includeOnlySelf = resolvePerAppVpnFilter(
            PerAppVpnConfig(PerAppVpnMode.Include, setOf(selfPkg)),
            selfPkg,
        )
        assertTrue(includeOnlySelf.allowedPackages.isEmpty())
        assertEquals(listOf(selfPkg), includeOnlySelf.disallowedPackages)
    }

    @Test
    fun manisServiceWireParserDecodesSnapshotExplainDnsAndAuditEnvelopes() {
        val snapshotJson = """
            {
              "protocol_version": 1,
              "ok": true,
              "source": "live_daemon",
              "data": {
                "revision": 7,
                "language": "zh",
                "status": {
                  "app_version": "0.1.0",
                  "core_version": "v1.19.33",
                  "controller_state": "connected",
                  "proxy_mode": "tun",
                  "routing_mode": "rule",
                  "active_connections": 12,
                  "upload_total_bytes": 4096,
                  "download_total_bytes": 16384,
                  "policy_group_count": 2,
                  "custom_doh_enabled_count": 1,
                  "custom_doh_total_count": 1
                },
                "policies": {
                  "routing_mode": "rule",
                  "global_target": "JP-01",
                  "groups": [
                    {
                      "name": "AI Platforms",
                      "strategy": "manual",
                      "allows_manual_selection": true,
                      "current": "US-01",
                      "saved_target": "US-01",
                      "latency_ms": 48,
                      "candidates": [
                        {"name": "US-01", "kind": "node", "latency_ms": 48, "alive": true}
                      ]
                    }
                  ]
                },
                "rules": {
                  "routing_mode": "rule",
                  "group_order": ["manual"],
                  "manual_rules": [
                    {"index": 0, "enabled": true, "is_compound": true, "expression": "AND,((PROCESS-NAME,chrome),(DOMAIN-SUFFIX,openai.com))", "target": "AI Platforms", "is_final": false}
                  ],
                  "local_groups": [],
                  "remote_sources": [],
                  "fallback_target": "DIRECT"
                },
                "config": {
                  "routing_mode": "rule",
                  "subscriptions": [
                    {"id": "source-1", "name": "Primary", "enabled": true, "url_host": "sub.example.invalid", "proxy_dns_count": 2}
                  ],
                  "single_nodes": [],
                  "custom_doh": ["https://dns.google/dns-query"],
                  "tailscale": {"enabled": true, "hostname": "manis-android"}
                }
              }
            }
        """.trimIndent()

        val snapRes = ManisServiceWireParser.parseSnapshotEnvelope(snapshotJson)
        assertTrue(snapRes.ok)
        val snap = snapRes.data
        assertNotNull(snap)
        assertEquals(7L, snap!!.revision)
        assertEquals("connected", snap.status.controllerState)
        assertEquals(12, snap.status.activeConnections)
        assertEquals("US-01", snap.policyGroups.first().current)
        assertEquals(48L, snap.policyGroups.first().latencyMs)
        assertTrue(snap.rules.manualRules.first().isCompound)
        assertTrue(snap.config.tailscaleEnabled)

        val explainJson = """
            {
              "protocol_version": 1,
              "ok": true,
              "source": "live_daemon",
              "data": {
                "target": "api.openai.com",
                "routing_mode": "rule",
                "matched_source": "manual",
                "matched_rule": "DOMAIN-SUFFIX,openai.com",
                "target_policy": "AI Platforms",
                "resolved_exit": "US-01",
                "resolved_ips": ["198.18.0.42"],
                "notes": ["Matched compound rule"]
              }
            }
        """.trimIndent()
        val explain = ManisServiceWireParser.parseExplainEnvelope(explainJson).data
        assertNotNull(explain)
        assertEquals("AI Platforms", explain!!.targetPolicy)
        assertEquals("US-01", explain.resolvedExit)
        assertEquals(listOf("198.18.0.42"), explain.resolvedIps)

        val dnsJson = """
            {
              "protocol_version": 1,
              "ok": true,
              "source": "live_daemon",
              "data": {
                "host": "api.openai.com",
                "record_type": "A",
                "status": 0,
                "ips": ["198.18.0.42"],
                "contains_fake_ip": true,
                "answers": [{"name": "api.openai.com", "record_type": 1, "ttl": 60, "data": "198.18.0.42"}]
              }
            }
        """.trimIndent()
        val dns = ManisServiceWireParser.parseDnsEnvelope(dnsJson).data
        assertNotNull(dns)
        assertTrue(dns!!.containsFakeIp)
        assertEquals("198.18.0.42", dns.answers.first().data)

        val renderJson = """
            {
              "protocol_version": 1,
              "ok": true,
              "source": "live_daemon",
              "data": {
                "yaml": "tun:\n  file-descriptor: 3\n",
                "warnings": [],
                "providers": 1,
                "nodes": 2,
                "groups": 3,
                "rules": 15,
                "mixedPort": 17890
              }
            }
        """.trimIndent()
        val rendered = ManisServiceWireParser.parseAndroidRenderEnvelope(renderJson).data
        assertNotNull(rendered)
        assertEquals(17890, rendered!!.mixedPort)
        assertEquals(15, rendered.rules)

        assertEquals("host-suffix", ManisServiceClient.mapRuleKindToStorageKey("DOMAIN-SUFFIX"))
        assertEquals("process-name", ManisServiceClient.mapRuleKindToStorageKey("PROCESS-NAME"))
        assertFalse(ManisServiceWireParser.parseSnapshotEnvelope("""{"ok":false,"error":{"code":"x","message":"bad"}}""").ok)
    }

    @Test
    fun manisServiceWireParserDecodesV3NodeSourcesManagedPoliciesSubscriptionDnsAndValidateConfig() {
        val v3Json = """
            {
              "protocol_version": 1,
              "ok": true,
              "source": "live_daemon",
              "data": {
                "revision": 12,
                "language": "zh",
                "status": {
                  "app_version": "3.0.0",
                  "controller_state": "offline",
                  "proxy_mode": "off",
                  "routing_mode": "rule",
                  "active_connections": 0,
                  "upload_total_bytes": 0,
                  "download_total_bytes": 0,
                  "policy_group_count": 1,
                  "custom_doh_enabled_count": 0,
                  "custom_doh_total_count": 0
                },
                "policies": {
                  "routing_mode": "rule",
                  "global_target": "JP-01",
                  "groups": []
                },
                "rules": {
                  "routing_mode": "rule",
                  "group_order": ["local-rule-1", "manual"],
                  "manual_rules": [
                    {"index": 0, "enabled": true, "is_final": false, "match_expression": "DOMAIN-SUFFIX,openai.com", "target_policy": "AI Platforms"}
                  ],
                  "local_groups": [
                    {
                      "id": "local-rule-1",
                      "name": "Corp",
                      "enabled": true,
                      "target_policy": "DIRECT",
                      "rule_count": 1,
                      "rules": [
                        {"index": 0, "enabled": true, "is_final": false, "match_expression": "DOMAIN-SUFFIX,corp.local", "target_policy": "DIRECT"}
                      ]
                    }
                  ],
                  "remote_sources": [
                    {
                      "id": "qx-rule-1",
                      "name": "AI",
                      "enabled": true,
                      "target_policy": "AI Platforms",
                      "rule_count": 2,
                      "preview_rules": ["DOMAIN-SUFFIX,openai.com", "DOMAIN-SUFFIX,claude.ai"]
                    }
                  ],
                  "final_target": "Proxy"
                },
                "config": {
                  "redacted": true,
                  "routing_mode": "rule",
                  "subscriptions": [
                    {
                      "id": "source-1",
                      "name": "Airport A",
                      "enabled": true,
                      "url_host": "sub.example.invalid",
                      "proxy_dns_count": 2,
                      "custom_proxy_dns": true,
                      "proxy_dns_hosts": ["223.5.5.5", "1.12.12.12"]
                    }
                  ],
                  "single_nodes": [
                    {"id": "saved-1", "name": "My VLESS", "enabled": true}
                  ],
                  "custom_proxy_dns": [],
                  "tailscale": {
                    "enabled": true,
                    "hostname": "pixel-9",
                    "has_auth_key": true,
                    "subnet_cidrs": ["192.168.10.0/24"]
                  }
                },
                "nodeSources": [
                  {
                    "id": "subscription:source-1",
                    "subscriptionId": "source-1",
                    "name": "Airport A",
                    "vehicle": "HTTPS",
                    "detail": "cached",
                    "nodes": [
                      {"name": "JP-01", "sourceId": "source-1", "region": "JP", "protocol": "Trojan", "latencyMs": 42, "selectedGlobal": true}
                    ]
                  }
                ],
                "managedPolicies": [
                  {
                    "id": "policy-1",
                    "name": "AI Platforms",
                    "strategy": "manual",
                    "icon": "bolt",
                    "matcherKind": "explicit",
                    "members": [
                      {"sourceId": "source-1", "nodeName": "JP-01"}
                    ]
                  }
                ],
                "subscriptionDns": [
                  {
                    "id": "source-1",
                    "custom": true,
                    "urls": ["https://223.5.5.5/dns-query"]
                  }
                ]
              }
            }
        """.trimIndent()

        val snap = ManisServiceWireParser.parseSnapshotEnvelope(v3Json).data
        assertNotNull(snap)
        assertEquals("Proxy", snap!!.rules.fallbackTarget)
        assertEquals("DOMAIN-SUFFIX,openai.com", snap.rules.manualRules.first().expression)
        assertEquals("AI Platforms", snap.rules.manualRules.first().target)
        assertEquals(2, snap.rules.remoteSources.first().previewRules.size)
        assertTrue(snap.config.subscriptions.first().customProxyDns)
        assertEquals(listOf("223.5.5.5", "1.12.12.12"), snap.config.subscriptions.first().proxyDnsHosts)
        assertEquals(1, snap.config.singleNodes.size)
        assertTrue(snap.config.tailscale.hasAuthKey)
        assertEquals(listOf("192.168.10.0/24"), snap.config.tailscale.subnetCidrs)
        assertEquals("JP", snap.nodeSources.first().nodes.first().region)
        assertTrue(snap.nodeSources.first().nodes.first().selectedGlobal)
        assertEquals("bolt", snap.managedPolicies.first().icon)
        assertEquals("JP-01", snap.managedPolicies.first().members.first().nodeName)
        assertTrue(snap.subscriptionDns.first().custom)

        val validateJson = """
            {
              "protocol_version": 1,
              "ok": true,
              "source": "live_daemon",
              "data": {
                "valid": true,
                "subscriptions": 2,
                "single_nodes": 1,
                "policy_groups": 4,
                "rule_sources": 3,
                "manual_rules": 5,
                "local_rule_groups": 2
              }
            }
        """.trimIndent()
        val validated = ManisServiceWireParser.parseValidateConfigEnvelope(validateJson).data
        assertNotNull(validated)
        assertTrue(validated!!.valid)
        assertEquals(2, validated.subscriptions)
        assertEquals(4, validated.policyGroups)
        assertTrue(validated.summary.contains("2 个订阅"))

        val parsedLines = ManisServiceClient.parseLocalRuleLines("github.com\nDOMAIN,api.openai.com\n# comment\nIP-CIDR,10.0.0.0/8,no-resolve")
        assertEquals(3, parsedLines.size)
        assertEquals("host-suffix", parsedLines[0].first.first().kind)
        assertEquals("github.com", parsedLines[0].first.first().parameter)
        assertEquals("host", parsedLines[1].first.first().kind)
        assertEquals("ip-cidr", parsedLines[2].first.first().kind)
    }
}
