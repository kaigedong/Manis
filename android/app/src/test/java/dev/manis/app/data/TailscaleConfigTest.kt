package dev.manis.app.data

import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertNull
import org.junit.Assert.assertTrue
import org.junit.Test

class TailscaleConfigTest {

    @Test
    fun normalizeTailscaleCidrMasksHostBitsAndRejectsInvalidInput() {
        assertEquals("192.168.1.0/24", normalizeTailscaleCidr("192.168.1.42/24"))
        assertEquals("10.0.0.0/8", normalizeTailscaleCidr(" 10.23.45.67/8 "))
        assertEquals("fd7a:115c:a1e0::/48", normalizeTailscaleCidr("fd7a:115c:a1e0:1234::1/48"))
        assertEquals("::/0", normalizeTailscaleCidr("fe80::1/0"))
        assertNull(normalizeTailscaleCidr("192.168.1.0/33"))
        assertNull(normalizeTailscaleCidr("example.com/24"))
        assertNull(normalizeTailscaleCidr("192.168.1.1"))
    }

    @Test
    fun hostnameAndAuthKeyValidationMatchDesktopRules() {
        assertEquals("manis-phone", normalizeTailscaleHostname(" Manis-Phone "))
        assertNull(normalizeTailscaleHostname("-bad"))
        assertNull(normalizeTailscaleHostname("bad-"))
        assertNull(normalizeTailscaleHostname("bad_name"))
        assertTrue(isValidTailscaleAuthKey("tskey-auth-k12345CNTRL-secret"))
        assertFalse(isValidTailscaleAuthKey("tskey-auth with space"))
        assertTrue(isValidTailscaleExitNode("100.64.0.1"))
        assertFalse(isValidTailscaleExitNode("node,other"))
        assertEquals(
            "https://headscale.example.com",
            normalizeTailscaleControlUrl(" https://headscale.example.com/ "),
        )
        assertEquals(
            "http://192.168.1.5:8080",
            normalizeTailscaleControlUrl("http://192.168.1.5:8080/"),
        )
        assertNull(normalizeTailscaleControlUrl("ftp://headscale.example.com"))
        assertNull(normalizeTailscaleControlUrl("https://user:pass@headscale.example.com"))
        assertNull(normalizeTailscaleControlUrl("https://headscale.example.com/bad space"))
    }

    @Test
    fun tailscaleConfigDefaultsAndToStringRedaction() {
        val defaults = TailscaleConfig()
        assertTrue(defaults.isEmptyDefault)
        assertEquals(DEFAULT_TAILSCALE_HOSTNAME, defaults.effectiveHostname)

        val secret = "tskey-auth-kSecretToken123"
        val configured = TailscaleConfig(
            enabled = true,
            authKey = secret,
            hostname = "pixel-home",
            subnetCidrs = listOf("192.168.50.0/24", "10.10.0.0/16"),
            exitNode = "100.64.0.9",
        )
        assertFalse(configured.isEmptyDefault)
        assertEquals("pixel-home", configured.effectiveHostname)
        assertFalse(configured.toString().contains(secret))
        assertTrue(configured.toString().contains("<redacted>"))
    }
}
