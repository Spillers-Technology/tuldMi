package us.spillerstech.tuldmi

import android.Manifest
import android.app.Dialog
import android.app.KeyguardManager
import android.app.NotificationManager
import android.content.ClipData
import android.content.ClipboardManager
import android.content.Intent
import android.content.pm.PackageManager
import android.os.Build
import android.os.Bundle
import android.os.PersistableBundle
import android.view.WindowManager
import android.webkit.JavascriptInterface
import android.webkit.WebSettings
import android.webkit.WebView
import androidx.activity.enableEdgeToEdge
import androidx.core.view.ViewCompat
import androidx.core.view.WindowInsetsCompat
import org.json.JSONObject
import org.json.JSONArray
import kotlin.concurrent.thread

class MainActivity : TauriActivity() {
    private val session by lazy { VisitSession.get(applicationContext) }
    private val keyguard by lazy { checkNotNull(getSystemService(KeyguardManager::class.java)) }
    @Volatile private var unlocked = false
    @Volatile private var visible = false
    @Volatile private var message: String? = null
    private var authenticating = false
    private var startOnResume = false
    private var automaticallyResumeVisit = true
    private var pendingInputLabels: List<String> = emptyList()
    private var browser: WebView? = null
    private var coverGeneration = 0L
    private var scanner: Dialog? = null
    private var pendingScan: Long? = null
    private var sendingVisit = false

    override fun onCreate(savedInstanceState: Bundle?) {
        window.addFlags(WindowManager.LayoutParams.FLAG_SECURE)
        enableEdgeToEdge()
        super.onCreate(savedInstanceState)
    }

    override fun onWebViewCreate(webView: WebView) {
        super.onWebViewCreate(webView)
        browser = webView
        webView.settings.apply {
            allowFileAccess = false
            allowContentAccess = false
            cacheMode = WebSettings.LOAD_NO_CACHE
            mixedContentMode = WebSettings.MIXED_CONTENT_NEVER_ALLOW
        }
        webView.isSaveEnabled = false
        webView.importantForAutofill = WebView.IMPORTANT_FOR_AUTOFILL_NO_EXCLUDE_DESCENDANTS
        ViewCompat.setOnApplyWindowInsetsListener(webView) { view, insets ->
            val edges = insets.getInsets(WindowInsetsCompat.Type.systemBars() or
                WindowInsetsCompat.Type.displayCutout() or WindowInsetsCompat.Type.ime())
            view.setPadding(edges.left, edges.top, edges.right, edges.bottom)
            WindowInsetsCompat.CONSUMED
        }
        // No remote navigation or frames. See the navigation guard and CSP in src-tauri.
        webView.addJavascriptInterface(Bridge(), "TuldMi")
    }

    override fun onResume() {
        super.onResume()
        visible = true
        if (allowed()) browser?.alpha = 1f
        if (allowed()) session.kick()
        if (startOnResume) startIfReady()
        pendingScan?.let { id ->
            pendingScan = null
            sendVisit(id)
        }
    }

    override fun onPause() {
        visible = false
        session.dualMicProbe.clear()
        scanner?.dismiss()
        scanner = null
        session.stopPlayback()
        super.onPause()
    }

    override fun onStop() {
        // A paused renderer can retain the old transcript until its next frame.
        coverGeneration++
        browser?.alpha = 0f
        lock()
        super.onStop()
    }

    private fun lock() {
        session.dualMicProbe.clear()
        unlocked = false
        startOnResume = false
        pendingScan = null
        message = null
        session.stopPlayback()
    }

    private fun allowed() = visible && unlocked && keyguard.isDeviceSecure && !keyguard.isDeviceLocked

    // The system owns the credential UI. A cancelled prompt never reveals history.
    @Suppress("DEPRECATION")
    private fun authenticate() {
        if (authenticating || !visible || allowed()) return
        val intent = keyguard.createConfirmDeviceCredentialIntent("Unlock tuldMi", "Access local visits")
        if (intent == null || !keyguard.isDeviceSecure) {
            message = "Set a secure screen lock in Android settings first."
            return
        }
        authenticating = true
        launchActivityForResult(intent) { result ->
            if (!authenticating) return@launchActivityForResult
            authenticating = false
            unlocked = result?.resultCode == RESULT_OK && keyguard.isDeviceSecure && !keyguard.isDeviceLocked
            message = if (unlocked) null else "Visits are still locked."
            if (unlocked) {
                try {
                    session.recover()
                    if (visible) browser?.alpha = 1f
                    session.kick()
                } catch (_: Exception) {
                    unlocked = false
                    message = "Cannot open encrypted visits. Check storage and unlock again."
                }
            }
        }
    }

    private fun granted(permission: String) =
        checkSelfPermission(permission) == PackageManager.PERMISSION_GRANTED

    private fun requestStart(autoResume: Boolean, argument: String) {
        if (session.commands.state != "idle") return
        automaticallyResumeVisit = autoResume
        pendingInputLabels = runCatching {
            val labels = JSONArray(argument)
            (0 until minOf(2, labels.length())).map { labels.optString(it).trim().take(48) }
        }.getOrDefault(emptyList())
        val missing = buildList {
            if (!granted(Manifest.permission.RECORD_AUDIO)) add(Manifest.permission.RECORD_AUDIO)
            if (Build.VERSION.SDK_INT >= 33 && !granted(Manifest.permission.POST_NOTIFICATIONS))
                add(Manifest.permission.POST_NOTIFICATIONS)
        }
        if (missing.isEmpty()) startIfReady()
        else requestPermissions(missing.toTypedArray()) {
            if (!unlocked) return@requestPermissions
            if (visible) startIfReady() else startOnResume = true
        }
    }

    private fun startMicTest(receiver: Boolean, receiverId: String) {
        if (session.commands.state != "idle") return
        if (!granted(Manifest.permission.RECORD_AUDIO)) {
            requestPermissions(arrayOf(Manifest.permission.RECORD_AUDIO)) {
                message = if (granted(Manifest.permission.RECORD_AUDIO)) "Tap Start test again when you’re ready."
                    else "Allow microphone access in Settings."
            }
            return
        }
        session.stopPlayback()
        session.dualMicProbe.start(if (receiver) receiverId else session.selectedMic, receiver)
    }

    private fun startIfReady() {
        startOnResume = false
        if (!allowed()) return
        try {
            session.start(automaticallyResumeVisit, pendingInputLabels)
        } catch (_: Exception) {
            message = "Visit could not start. Check microphone and notification access."
        }
    }

    private fun copy(id: Long, plain: Boolean) {
        val clip = ClipData.newPlainText("Visit", session.transcript(id, plain))
        clip.description.extras = PersistableBundle().apply {
            putBoolean("android.content.extra.IS_SENSITIVE", true)
        }
        if (!allowed()) return
        checkNotNull(getSystemService(ClipboardManager::class.java)).setPrimaryClip(clip)
        message = "Transcript copied."
    }

    private fun sendVisit(id: Long) {
        if (!allowed() || session.commands.state != "idle" || sendingVisit || scanner?.isShowing == true) return
        if (!granted(Manifest.permission.CAMERA)) {
            requestPermissions(arrayOf(Manifest.permission.CAMERA)) {
                if (!granted(Manifest.permission.CAMERA)) {
                    message = "Allow camera access to scan the desktop’s pairing code."
                } else if (unlocked && visible) {
                    sendVisit(id)
                } else if (unlocked) {
                    pendingScan = id
                }
            }
            return
        }
        scanner = scanDesktopCode { code ->
            if (!allowed() || sendingVisit) return@scanDesktopCode
            sendingVisit = true
            message = "Sending visit to the desktop…"
            thread(name = "visit-transfer") {
                val result = try {
                    transferMessage(PhoneTransfer.send(code, session.store.transfer(id)))
                } catch (e: Exception) {
                    e.message?.takeIf { e is IllegalStateException && it.length in 1..160 }
                        ?: "Couldn’t send this visit. Check the desktop and try a fresh code."
                }
                runOnUiThread {
                    sendingVisit = false
                    if (allowed()) message = result
                }
            }
        }
    }

    private inner class Bridge {
        @JavascriptInterface fun lockedScreenReady() {
            runOnUiThread {
                val view = browser ?: return@runOnUiThread
                if (!visible || unlocked || view.alpha != 0f) return@runOnUiThread
                view.postVisualStateCallback(coverGeneration, object : WebView.VisualStateCallback() {
                    override fun onComplete(requestId: Long) {
                        if (visible && requestId == coverGeneration) view.alpha = 1f
                    }
                })
            }
        }

        private fun locked() = JSONObject().put("locked", true)
            .put("message", message ?: JSONObject.NULL).toString()

        @JavascriptInterface fun snapshot(): String {
            if (!allowed()) return locked()
            return try {
                val result = session.snapshot()
                    .put("locked", false)
                    .put("phoneTransfer", true)
                    .put("sendingVisit", sendingVisit)
                    .put("mic", granted(Manifest.permission.RECORD_AUDIO))
                    .put("notifications", checkNotNull(getSystemService(NotificationManager::class.java)).areNotificationsEnabled())
                    .put("model", NativeSpeech.status(applicationContext))
                    .put("upgradeModels", JSONObject().put("small", NativeSpeech.status(applicationContext, PhoneModel.SMALL))
                        .put("large", NativeSpeech.status(applicationContext, PhoneModel.LARGE)))
                    .put("message", message ?: NativeSpeech.failure ?: JSONObject.NULL)
                    .toString()
                if (allowed()) result else locked()
            } catch (_: Exception) {
                unlocked = false
                session.stopPlayback()
                message = "Cannot open encrypted visits. Check storage and unlock again."
                locked()
            }
        }

        @JavascriptInterface fun micTestSnapshot(): String =
            if (allowed()) session.dualMicProbe.snapshot().toString() else "null"

        @JavascriptInterface fun action(name: String, arg: String) {
            runOnUiThread {
                try {
                    if (name == "unlock") authenticate()
                    else if (allowed()) {
                        message = null
                        when (name) {
                            "lock" -> lock()
                            "start", "startManual" -> requestStart(name == "start", arg)
                            "enableAutoResume", "disableAutoResume" -> session.setAutoResume(name == "enableAutoResume")
                            "selectMic" -> session.selectMic(arg)
                            "startMicTest", "startReceiverTest" -> startMicTest(name == "startReceiverTest", arg)
                            "stopMicTest" -> session.dualMicProbe.stop()
                            "clearMicTest" -> session.dualMicProbe.clear()
                            "replayPhoneMic", "replayHeadsetMic" -> if (session.commands.state == "idle")
                                session.dualMicProbe.replay(if (name == "replayPhoneMic") 0 else 1)
                            "pause" -> session.pause()
                            "resume" -> session.resume()
                            "stop" -> session.stop()
                            "download" -> NativeSpeech.download(applicationContext)
                            "downloadSmall" -> NativeSpeech.download(applicationContext, PhoneModel.SMALL)
                            "downloadLarge" -> NativeSpeech.download(applicationContext, PhoneModel.LARGE)
                            "upgradeSmall", "chargeSmall" -> session.queueUpgrade(arg.toLong(), PhoneModel.SMALL, name == "chargeSmall")
                            "upgradeLarge", "chargeLarge" -> session.queueUpgrade(arg.toLong(), PhoneModel.LARGE, name == "chargeLarge")
                            "pauseUpgrades", "playUpgrades" -> session.pauseUpgrades(name == "pauseUpgrades")
                            "retryUpgrade", "cancelUpgrade" -> session.editUpgrade(arg.toLong(), name == "retryUpgrade")
                            "retry" -> session.retry()
                            "delete" -> session.delete(arg.toLong())
                            "retention" -> session.retention(arg.toInt())
                            "replay" -> session.replay(arg.toLong())
                            "replayVisit" -> session.replayVisit(arg.toLong())
                            "stopPlayback" -> session.stopPlayback()
                            "copy", "copyPlain" -> copy(arg.toLong(), name == "copyPlain")
                            "shareTranscript" -> {
                                val text = session.transcript(arg.toLong(), plain = false)
                                if (allowed()) startActivity(Intent.createChooser(Intent(Intent.ACTION_SEND)
                                    .setType("text/plain").putExtra(Intent.EXTRA_TEXT, text), "Share visit transcript"))
                            }
                            "sendDesktop" -> sendVisit(arg.toLong())
                        }
                    }
                } catch (_: Exception) {
                    message = "Action failed. Check visit status, permissions and storage."
                }
            }
        }
    }
}
