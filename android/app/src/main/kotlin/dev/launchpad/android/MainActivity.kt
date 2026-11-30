package dev.launchpad.android

import android.content.Intent
import android.os.Bundle
import androidx.lifecycle.lifecycleScope
import androidx.activity.ComponentActivity
import androidx.activity.compose.setContent
import androidx.activity.enableEdgeToEdge
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.imePadding
import androidx.compose.foundation.layout.navigationBarsPadding
import androidx.compose.foundation.layout.padding
import androidx.compose.material3.SnackbarHost
import androidx.compose.material3.SnackbarHostState
import androidx.compose.runtime.Composable
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.getValue
import androidx.compose.runtime.remember
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.platform.LocalContext
import androidx.compose.ui.input.pointer.pointerInput
import kotlinx.coroutines.launch
import androidx.compose.ui.unit.dp
import androidx.lifecycle.compose.collectAsStateWithLifecycle
import dev.launchpad.android.ui.ConnectScreen
import dev.launchpad.android.ui.LaunchpadTheme

/** The one activity. The Custom Tab of the sign-in returns here (`dev.launchpad.android://signed-in`, which carries nothing). */
class MainActivity : ComponentActivity() {
    override fun onCreate(savedInstanceState: Bundle?) {
        enableEdgeToEdge()
        super.onCreate(savedInstanceState)
        Graph.init(application)
        dev.launchpad.android.data.Presence.start()
        // A link or a share that started the app (once: not again after a configuration change).
        if (savedInstanceState == null) dev.launchpad.android.ui.Links.handle(this, intent)
        askNotifications()
        setContent {
            val settings by Graph.store.settings.collectAsStateWithLifecycle()
            LaunchpadTheme(settings.theme) { AppRoot() }
        }
    }

    private val notificationPermission = registerForActivityResult(androidx.activity.result.contract.ActivityResultContracts.RequestPermission()) { granted ->
        if (granted) dev.launchpad.android.push.Push.register()
    }

    /**
     * Android 13+: notifications need the owner's yes, asked once after this phone is connected. The phone is
     * Launchpad's only notification channel; a no keeps everything else working (This phone → Notifications).
     */
    private fun askNotifications() {
        if (android.os.Build.VERSION.SDK_INT < 33) return
        val prefs = getSharedPreferences("app", MODE_PRIVATE)
        lifecycleScope.launch {
            Graph.linked.collect { linked ->
                val granted = checkSelfPermission(android.Manifest.permission.POST_NOTIFICATIONS) == android.content.pm.PackageManager.PERMISSION_GRANTED
                if (linked && !granted && !prefs.getBoolean("asked_notifications", false)) {
                    prefs.edit().putBoolean("asked_notifications", true).apply()
                    notificationPermission.launch(android.Manifest.permission.POST_NOTIFICATIONS)
                }
            }
        }
    }

    override fun onNewIntent(intent: Intent) {
        super.onNewIntent(intent)
        setIntent(intent)
        dev.launchpad.android.ui.Links.handle(this, intent)
    }
}

/** Connect when this phone is not a device of a Home; else the phone shell (Today · Chats · Agents · More). */
@Composable
fun AppRoot() {
    val linked by Graph.linked.collectAsStateWithLifecycle()
    val snackbar = remember { SnackbarHostState() }
    LaunchedEffect(Unit) { Graph.toasts.collect { snackbar.showSnackbar(it) } }
    LaunchedEffect(Unit) {
        dev.launchpad.android.ui.Snacks.undo.collect { u ->
            if (snackbar.showSnackbar(u.message, actionLabel = "Undo", duration = androidx.compose.material3.SnackbarDuration.Short) == androidx.compose.material3.SnackbarResult.ActionPerformed) Graph.scope.launch { u.undo() }
        }
    }
    // Every touch counts as the owner using the phone (presence and "seen").
    Box(Modifier.fillMaxSize().pointerInput(Unit) {
        awaitPointerEventScope { while (true) { awaitPointerEvent(androidx.compose.ui.input.pointer.PointerEventPass.Initial); dev.launchpad.android.data.Presence.input() } }
    }) {
        if (!linked) ConnectScreen() else dev.launchpad.android.ui.Shell()
        SnackbarHost(snackbar, Modifier.align(Alignment.BottomCenter).navigationBarsPadding().imePadding().padding(bottom = 88.dp))
    }
}
