package dev.renandrop.app

import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertNull
import org.junit.Assert.assertTrue
import org.junit.Test

class UpdaterTest {
    @Test
    fun newerComparesNumerically() {
        assertTrue(Updater.isNewer("0.0.10", "0.0.9"))
        assertTrue(Updater.isNewer("v0.1.0", "0.0.99"))
        assertTrue(Updater.isNewer("1.0.0\n", "0.9.9"))
        assertFalse(Updater.isNewer("0.0.4", "0.0.4"))
        assertFalse(Updater.isNewer("0.0.3", "0.0.4"))
    }

    @Test
    fun garbageIsNeverNewer() {
        assertFalse(Updater.isNewer("", "0.0.1"))
        assertFalse(Updater.isNewer("<html>", "0.0.1"))
        assertFalse(Updater.isNewer("1.2", "0.0.1"))
        assertFalse(Updater.isNewer("1.x.0", "0.0.1"))
    }

    @Test
    fun sumForFindsTheApkLine() {
        val a = "a".repeat(64)
        val b = "b".repeat(64)
        val sums = "$a  renandrop-linux-x86_64\n$b  RenanDrop.apk\n"
        assertEquals(b, Updater.sumFor(sums, "RenanDrop.apk"))
        assertEquals(b, Updater.sumFor("$b *RenanDrop.apk", "RenanDrop.apk"))
        assertNull(Updater.sumFor("$a  renandrop-linux-x86_64\n", "RenanDrop.apk"))
        assertNull(Updater.sumFor("abc  RenanDrop.apk", "RenanDrop.apk"))
    }
}
