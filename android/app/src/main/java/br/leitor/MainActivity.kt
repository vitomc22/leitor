package br.leitor

import android.Manifest
import android.content.BroadcastReceiver
import android.content.Context
import android.content.Intent
import android.content.IntentFilter
import android.content.pm.PackageManager
import android.net.Uri
import android.os.BatteryManager
import android.os.Bundle
import android.os.ParcelFileDescriptor
import android.provider.OpenableColumns
import android.util.Log
import android.view.WindowInsets
import android.view.WindowInsetsController
import androidx.activity.ComponentActivity
import androidx.activity.compose.setContent
import androidx.activity.result.contract.ActivityResultContracts
import androidx.activity.viewModels
import androidx.compose.foundation.background
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.material3.Text
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.collectAsState
import androidx.compose.runtime.getValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.clip
import androidx.compose.ui.unit.dp
import androidx.compose.ui.unit.sp
import br.leitor.ui.AppTab
import br.leitor.ui.AppViewModel
import br.leitor.ui.screens.LibraryScreen
import br.leitor.ui.screens.LuminaShell
import br.leitor.ui.screens.ReaderScreen
import br.leitor.ui.screens.SettingsScreen
import br.leitor.ui.screens.VocabularyScreen
import br.leitor.ui.theme.LocalLuminaPalette
import br.leitor.ui.theme.LuminaTheme
import br.leitor.ui.theme.PlusJakartaSans
import kotlinx.coroutines.delay
import java.io.File

class MainActivity : ComponentActivity() {
    private val vm: AppViewModel by viewModels()

    private val pickPdf = registerForActivityResult(ActivityResultContracts.OpenDocument()) { uri ->
        if (uri != null) deliverContentUri(uri)
    }

    private val batteryReceiver = object : BroadcastReceiver() {
        override fun onReceive(context: Context, intent: Intent) {
            val scale = intent.getIntExtra(BatteryManager.EXTRA_SCALE, 100).coerceAtLeast(1)
            val level = intent.getIntExtra(BatteryManager.EXTRA_LEVEL, 100) * 100 / scale
            val plugged = intent.getIntExtra(BatteryManager.EXTRA_PLUGGED, 0)
            vm.onBatteryChanged(level, plugged != 0)
        }
    }

    override fun onCreate(savedInstanceState: Bundle?) {
        super.onCreate(savedInstanceState)

        if (checkSelfPermission(Manifest.permission.POST_NOTIFICATIONS) != PackageManager.PERMISSION_GRANTED) {
            requestPermissions(arrayOf(Manifest.permission.POST_NOTIFICATIONS), 2)
        }

        vm.attachHost(
            openFd = { uri -> openFdForUri(uri) },
            onService = { title, pct, state -> updateTranslateService(title, pct, state) },
        )

        registerReceiver(batteryReceiver, IntentFilter(Intent.ACTION_BATTERY_CHANGED))
        handleLaunchIntent(intent)

        setContent {
            val state by vm.ui.collectAsState()
            LuminaTheme(mode = state.prefs.theme) {
                val palette = LocalLuminaPalette.current
                Box(modifier = Modifier.fillMaxSize().background(palette.surface)) {
                    if (state.tab == AppTab.READER && state.reader.book != null) {
                        ReaderScreen(
                            reader = state.reader,
                            prefs = state.prefs,
                            speaker = vm.speaker,
                            onBackToLibrary = vm::closeReaderToLibrary,
                            onGoToPage = vm::goToPage,
                            onSetViewMode = vm::setViewMode,
                            onViewportWidthPx = vm::setRenderViewportWidth,
                            onWordTap = vm::lookupWord,
                            onDismissWord = vm::dismissWordCard,
                            onSaveWord = vm::saveActiveWordToVocab,
                            onRequestOcr = vm::requestOcrForCurrentPage,
                            onCycleTheme = vm::cycleTheme,
                            onUpdatePrefs = vm::updatePrefs,
                        )
                    } else {
                        LuminaShell(
                            state = state,
                            onSelectTab = vm::selectTab,
                            onAddBook = { pickPdf.launch(arrayOf("application/pdf")) },
                            onToggleTheme = vm::cycleTheme,
                            onSearchChange = vm::setSearchQuery,
                        ) { contentMod ->
                            when (state.tab) {
                                AppTab.LIBRARY -> LibraryScreen(
                                    state = state,
                                    onOpenBook = vm::openBook,
                                    onAddBook = { pickPdf.launch(arrayOf("application/pdf")) },
                                    onRefreshCover = vm::refreshCover,
                                    onEditBookMeta = vm::updateBookMeta,
                                    onDeleteBook = vm::deleteBook,
                                    modifier = contentMod,
                                )

                                AppTab.VOCABULARY -> VocabularyScreen(
                                    vocab = state.vocab,
                                    mode = state.vocabMode,
                                    query = state.vocabQuery,
                                    speaker = vm.speaker,
                                    onModeChange = vm::setVocabMode,
                                    onQueryChange = vm::setVocabQuery,
                                    onReview = vm::reviewVocab,
                                    onDelete = vm::deleteVocab,
                                    modifier = contentMod,
                                )

                                AppTab.SETTINGS -> SettingsScreen(
                                    prefs = state.prefs,
                                    assetsReady = state.assetsReady,
                                    onUpdatePrefs = vm::updatePrefs,
                                    onRefreshCovers = vm::refreshAllMissingCovers,
                                    modifier = contentMod,
                                )

                                AppTab.READER -> Unit
                            }
                        }
                    }

                    state.toast?.let { msg ->
                        LaunchedEffect(msg) {
                            delay(2400)
                            vm.clearToast()
                        }
                        Box(
                            modifier = Modifier
                                .align(Alignment.BottomCenter)
                                .padding(bottom = 28.dp)
                                .clip(RoundedCornerShape(999.dp))
                                .background(palette.surfaceHigh)
                                .padding(horizontal = 18.dp, vertical = 10.dp),
                        ) {
                            Text(
                                text = msg,
                                fontFamily = PlusJakartaSans,
                                fontSize = 13.sp,
                                color = palette.onSurface,
                            )
                        }
                    }
                }
            }
        }

        window.decorView.post {
            window.insetsController?.apply {
                hide(WindowInsets.Type.systemBars())
                systemBarsBehavior = WindowInsetsController.BEHAVIOR_SHOW_TRANSIENT_BARS_BY_SWIPE
            }
        }
    }

    override fun onNewIntent(intent: Intent) {
        super.onNewIntent(intent)
        setIntent(intent)
        handleLaunchIntent(intent)
    }

    override fun onDestroy() {
        runCatching { unregisterReceiver(batteryReceiver) }
        super.onDestroy()
    }

    private fun handleLaunchIntent(intent: Intent?) {
        if (intent == null) return
        val addPath = intent.getStringExtra("add")
        if (!addPath.isNullOrBlank()) {
            deliverFilePath(addPath)
            return
        }
        val tabExtra = intent.getStringExtra("tab")
        when (tabExtra) {
            "library" -> vm.selectTab(AppTab.LIBRARY)
            "vocab" -> vm.selectTab(AppTab.VOCABULARY)
            "settings" -> vm.selectTab(AppTab.SETTINGS)
        }
        if (Intent.ACTION_VIEW == intent.action && intent.data != null) {
            val data = intent.data!!
            if (data.scheme == "file" && data.path != null) {
                deliverFilePath(data.path!!)
            } else {
                deliverContentUri(data)
            }
        }
    }

    private fun deliverFilePath(path: String) {
        runCatching {
            val f = File(path)
            val pfd = ParcelFileDescriptor.open(f, ParcelFileDescriptor.MODE_READ_ONLY)
            vm.importBook(pfd.detachFd(), "file://${f.absolutePath}", f.name, openImmediately = true)
        }.onFailure { Log.e("leitor", "abrir $path: $it") }
    }

    private fun deliverContentUri(uri: Uri) {
        runCatching {
            contentResolver.takePersistableUriPermission(uri, Intent.FLAG_GRANT_READ_URI_PERMISSION)
        }
        runCatching {
            val pfd = contentResolver.openFileDescriptor(uri, "r") ?: return
            var name = ""
            contentResolver.query(uri, arrayOf(OpenableColumns.DISPLAY_NAME), null, null, null)?.use { c ->
                if (c.moveToFirst()) name = c.getString(0).orEmpty()
            }
            vm.importBook(pfd.detachFd(), uri.toString(), name, openImmediately = true)
        }.onFailure { Log.e("leitor", "abrir uri: $it") }
    }

    private fun openFdForUri(uri: String): Int = runCatching {
        if (uri.startsWith("file://")) {
            ParcelFileDescriptor.open(File(uri.removePrefix("file://")), ParcelFileDescriptor.MODE_READ_ONLY).detachFd()
        } else {
            contentResolver.openFileDescriptor(Uri.parse(uri), "r")?.detachFd() ?: -1
        }
    }.onFailure { Log.e("leitor", "openFd $uri: $it") }.getOrDefault(-1)

    private fun updateTranslateService(title: String, pct: Int, state: Int) {
        val intent = Intent(this, TranslateService::class.java)
        if (state == 0) {
            stopService(intent)
            return
        }
        intent.putExtra("title", title).putExtra("pct", pct).putExtra("state", state)
        runCatching { startForegroundService(intent) }
            .onFailure { Log.w("leitor", "service: ${it.message}") }
    }
}
