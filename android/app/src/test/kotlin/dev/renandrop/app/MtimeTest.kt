package dev.renandrop.app

import kotlin.test.Test
import kotlin.test.assertEquals

class MtimeTest {
    private val ms = 1_796_729_306_633L

    @Test
    fun milissegundosPassamDireto() = assertEquals(ms, normalizeMtime(ms))

    @Test
    fun segundosViramMilissegundos() = assertEquals(1_796_729_306_000L, normalizeMtime(1_796_729_306L))

    @Test
    fun microssegundosViramMilissegundos() = assertEquals(ms, normalizeMtime(ms * 1000))

    @Test
    fun vazioOuNegativoFicaSemData() {
        assertEquals(0L, normalizeMtime(0))
        assertEquals(0L, normalizeMtime(-1))
    }

    @Test
    fun valorEnormeNaoQuebra() = assertEquals(9_223_372_036_854L, normalizeMtime(Long.MAX_VALUE))
}
