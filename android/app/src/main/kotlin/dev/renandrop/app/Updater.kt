package dev.renandrop.app

import android.app.PendingIntent
import android.content.BroadcastReceiver
import android.content.Context
import android.content.Intent
import android.content.pm.PackageInstaller
import android.os.Build
import android.os.Handler
import android.os.Looper
import android.os.SystemClock
import org.json.JSONArray
import java.io.File
import java.net.HttpURLConnection
import java.net.URL
import java.security.MessageDigest

/**
 * Aviso de atualização do APK (instalado fora da loja): consulta os releases do GitHub ao abrir o app
 * (no máximo a cada 6 h), e o botão baixa o `RenanDrop.apk`, confere o SHA-256 do `SHA256SUMS` e abre
 * o instalador do Android. A versão do APK vem do asset `RenanDrop.apk.version` (a tag do release é a
 * versão do app do PC, que anda separada). O Android só aceita o APK assinado com a mesma keystore.
 */
object Updater {
    sealed class State {
        object Idle : State()
        data class Available(val version: String, val apkUrl: String, val sumsUrl: String) : State()
        data class Downloading(val version: String, val percent: Int) : State()
        data class Installing(val version: String) : State()
    }

    var state: State = State.Idle
        private set
    var onChange: ((State) -> Unit)? = null
    var onError: ((String) -> Unit)? = null

    private val main = Handler(Looper.getMainLooper())
    private var lastCheck = 0L
    private var checking = false
    private var waiting: ((Boolean?) -> Unit)? = null

    private const val API = "https://api.github.com/repos/renanrmsantos14/renandrop/releases?per_page=10"
    private const val APK = "RenanDrop.apk"
    private const val VERSION_ASSET = "RenanDrop.apk.version"
    private const val SUMS = "SHA256SUMS"
    private const val INTERVAL_MS = 6 * 60 * 60 * 1000L

    private fun set(s: State) = main.post { state = s; onChange?.invoke(s) }
    private fun fail(msg: String) = main.post { onError?.invoke(msg) }

    /**
     * Procura em segundo plano. Ao abrir o app é silencioso em erro (sem rede não é problema do usuário) e respeita o intervalo.
     * Com [force] (botão "Verificar atualizações") procura na hora, e [done] recebe na thread principal: `true` há versão nova,
     * `false` já está na mais recente, `null` não deu para consultar.
     */
    fun check(current: String = BuildConfig.VERSION_NAME, force: Boolean = false, done: ((Boolean?) -> Unit)? = null) {
        if (state !is State.Idle) {
            done?.invoke(true)
            return
        }
        if (checking) {
            if (done != null) waiting = done
            return
        }
        val now = SystemClock.elapsedRealtime()
        if (!force && lastCheck != 0L && now - lastCheck < INTERVAL_MS) return
        checking = true
        lastCheck = now
        waiting = done
        Thread {
            var found: Boolean? = false
            try {
                val arr = JSONArray(get(API))
                for (i in 0 until arr.length()) {
                    val r = arr.getJSONObject(i)
                    if (r.optBoolean("draft") || r.optBoolean("prerelease")) continue
                    val assets = r.getJSONArray("assets")
                    val urls = HashMap<String, String>()
                    for (j in 0 until assets.length()) {
                        val a = assets.getJSONObject(j)
                        urls[a.getString("name")] = a.getString("browser_download_url")
                    }
                    val apk = urls[APK] ?: continue
                    val sums = urls[SUMS] ?: continue
                    val verUrl = urls[VERSION_ASSET] ?: continue
                    // O release mais novo com APK decide: se ele não é maior, não há atualização.
                    val v = get(verUrl).trim()
                    if (isNewer(v, current)) {
                        set(State.Available(v, apk, sums))
                        found = true
                    }
                    break
                }
            } catch (_: Exception) {
                lastCheck = 0L
                found = null
            } finally {
                main.post {
                    checking = false
                    waiting?.invoke(found)
                    waiting = null
                }
            }
        }.start()
    }

    /** Baixa, confere e abre o instalador. */
    fun install(ctx: Context) {
        val a = state as? State.Available ?: return
        val app = ctx.applicationContext
        offered = a
        set(State.Downloading(a.version, 0))
        Thread {
            try {
                val expected = sumFor(get(a.sumsUrl), APK) ?: error("SHA256SUMS sem o $APK")
                val dir = File(app.cacheDir, "update").apply { mkdirs() }
                val file = File(dir, APK)
                download(a.apkUrl, file) { set(State.Downloading(a.version, it)) }
                val got = sha256(file)
                if (!got.equals(expected, ignoreCase = true)) {
                    file.delete()
                    error("o arquivo baixado não confere com o SHA256SUMS")
                }
                set(State.Installing(a.version))
                commit(app, file)
            } catch (e: Exception) {
                set(a)
                fail("Atualização falhou: ${e.message ?: e.javaClass.simpleName}")
            }
        }.start()
    }

    /** Chamado pelo [InstallReceiver] quando o instalador termina sem sucesso. */
    internal fun installFailed(msg: String?) {
        offered?.let { set(it) }
        fail("Atualização não instalada${msg?.let { ": $it" } ?: ""}")
    }

    /** Última versão oferecida: o aviso volta se o usuário cancelar a instalação. */
    private var offered: State.Available? = null

    private fun commit(ctx: Context, file: File) {
        val pi = ctx.packageManager.packageInstaller
        val params = PackageInstaller.SessionParams(PackageInstaller.SessionParams.MODE_FULL_INSTALL).apply {
            setAppPackageName(ctx.packageName)
            if (Build.VERSION.SDK_INT >= 31) setRequireUserAction(PackageInstaller.SessionParams.USER_ACTION_NOT_REQUIRED)
        }
        val id = pi.createSession(params)
        pi.openSession(id).use { s ->
            s.openWrite(APK, 0, file.length()).use { out ->
                file.inputStream().use { it.copyTo(out, 1 shl 16) }
                s.fsync(out)
            }
            val i = Intent(ctx, InstallReceiver::class.java).setAction(InstallReceiver.ACTION)
            val flags = PendingIntent.FLAG_UPDATE_CURRENT or (if (Build.VERSION.SDK_INT >= 31) PendingIntent.FLAG_MUTABLE else 0)
            s.commit(PendingIntent.getBroadcast(ctx, 21, i, flags).intentSender)
        }
    }

    private fun open(url: String): HttpURLConnection = (URL(url).openConnection() as HttpURLConnection).apply {
        connectTimeout = 15_000
        readTimeout = 30_000
        instanceFollowRedirects = true
        setRequestProperty("User-Agent", "RenanDrop-Android")
        setRequestProperty("Accept", "application/vnd.github+json, */*")
    }

    private fun get(url: String): String {
        val c = open(url)
        try {
            if (c.responseCode !in 200..299) error("HTTP ${c.responseCode}")
            return c.inputStream.bufferedReader().use { it.readText() }
        } finally {
            c.disconnect()
        }
    }

    private fun download(url: String, to: File, progress: (Int) -> Unit) {
        val c = open(url)
        try {
            if (c.responseCode !in 200..299) error("HTTP ${c.responseCode}")
            val total = c.contentLengthLong
            var done = 0L
            var last = -1
            c.inputStream.use { inp ->
                to.outputStream().use { out ->
                    val buf = ByteArray(1 shl 16)
                    while (true) {
                        val n = inp.read(buf)
                        if (n < 0) break
                        out.write(buf, 0, n)
                        done += n
                        if (total > 0) {
                            val p = (done * 100 / total).toInt()
                            if (p != last) { last = p; progress(p) }
                        }
                    }
                }
            }
        } finally {
            c.disconnect()
        }
    }

    private fun sha256(f: File): String {
        val md = MessageDigest.getInstance("SHA-256")
        f.inputStream().use { inp ->
            val buf = ByteArray(1 shl 16)
            while (true) {
                val n = inp.read(buf)
                if (n < 0) break
                md.update(buf, 0, n)
            }
        }
        return md.digest().joinToString("") { "%02x".format(it) }
    }

    /** `X.Y.Z` estritamente maior que [current]. Texto que não é versão nunca é "mais novo". */
    fun isNewer(candidate: String, current: String): Boolean {
        fun parse(v: String) = v.trim().removePrefix("v").split('.').let { p -> if (p.size == 3) p.map { it.toIntOrNull() } else null }
        val a = parse(candidate) ?: return false
        val b = parse(current) ?: return false
        if (a.any { it == null } || b.any { it == null }) return false
        for (i in 0..2) if (a[i] != b[i]) return a[i]!! > b[i]!!
        return false
    }

    /** Hash do [name] num arquivo no formato do `sha256sum` (`<hash>  <nome>`). */
    fun sumFor(sums: String, name: String): String? = sums.lineSequence()
        .map { it.trim().split(Regex("\\s+"), limit = 2) }
        .firstOrNull { it.size == 2 && it[1].removePrefix("*") == name && it[0].length == 64 }
        ?.get(0)
}

/** Resultado da sessão do instalador: pede a confirmação do usuário ou avisa a falha. Não exportado. */
class InstallReceiver : BroadcastReceiver() {
    override fun onReceive(context: Context, intent: Intent) {
        if (intent.action != ACTION) return
        when (intent.getIntExtra(PackageInstaller.EXTRA_STATUS, PackageInstaller.STATUS_FAILURE)) {
            PackageInstaller.STATUS_PENDING_USER_ACTION -> {
                val confirm = if (Build.VERSION.SDK_INT >= 33) {
                    intent.getParcelableExtra(Intent.EXTRA_INTENT, Intent::class.java)
                } else {
                    @Suppress("DEPRECATION")
                    intent.getParcelableExtra(Intent.EXTRA_INTENT)
                }
                confirm?.let { context.startActivity(it.addFlags(Intent.FLAG_ACTIVITY_NEW_TASK)) }
            }
            PackageInstaller.STATUS_SUCCESS -> Unit // o processo é substituído pelo app novo
            else -> Updater.installFailed(intent.getStringExtra(PackageInstaller.EXTRA_STATUS_MESSAGE))
        }
    }

    companion object {
        const val ACTION = "dev.renandrop.app.INSTALL_STATUS"
    }
}
