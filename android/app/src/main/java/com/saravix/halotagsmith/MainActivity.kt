package com.saravix.halotagsmith

import android.os.Bundle
import android.view.KeyEvent
import androidx.activity.ComponentActivity
import androidx.activity.compose.BackHandler
import androidx.activity.compose.LocalActivity
import androidx.activity.compose.setContent
import androidx.activity.enableEdgeToEdge
import androidx.activity.viewModels
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.BoxWithConstraints
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.WindowInsets
import androidx.compose.foundation.layout.fillMaxHeight
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.imePadding
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.safeDrawing
import androidx.compose.foundation.layout.width
import androidx.compose.foundation.layout.windowInsetsPadding
import androidx.compose.material3.SnackbarDuration
import androidx.compose.material3.SnackbarHost
import androidx.compose.material3.SnackbarHostState
import androidx.compose.material3.SnackbarResult
import androidx.compose.material3.Surface
import androidx.compose.material3.VerticalDivider
import androidx.compose.runtime.Composable
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.getValue
import androidx.compose.runtime.remember
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.unit.dp
import androidx.lifecycle.Lifecycle
import androidx.lifecycle.compose.LifecycleEventEffect
import androidx.lifecycle.compose.collectAsStateWithLifecycle

class MainActivity : ComponentActivity() {
    private val model: Model by viewModels()

    override fun onCreate(savedInstanceState: Bundle?) {
        super.onCreate(savedInstanceState)
        enableEdgeToEdge()
        setContent {
            val ui by model.ui.collectAsStateWithLifecycle()
            TagsmithTheme(ui.look) {
                Surface(Modifier.fillMaxSize()) { Tagsmith(ui, model) }
            }
        }
    }

    override fun onKeyDown(keyCode: Int, event: KeyEvent): Boolean {
        if (keyCode != KeyEvent.KEYCODE_MEDIA_PLAY_PAUSE || !model.ui.value.plain()) return super.onKeyDown(keyCode, event)
        model.playOrPause()
        return true
    }

    /** With a keyboard, as in the desktop app. */
    override fun onKeyShortcut(keyCode: Int, event: KeyEvent): Boolean {
        if (!event.isCtrlPressed || !model.ui.value.plain()) return super.onKeyShortcut(keyCode, event)
        when (keyCode) {
            KeyEvent.KEYCODE_S -> if (model.ui.value.shown?.overview?.unsaved == true) model.save()
            KeyEvent.KEYCODE_O -> model.backToStart()
            KeyEvent.KEYCODE_A -> model.selectAll()
            // (Ctrl and Space is Android's own.)
            KeyEvent.KEYCODE_P -> model.playOrPause()
            else -> return super.onKeyShortcut(keyCode, event)
        }
        return true
    }
}

/** Files are shown and nothing is over them. */
private fun Ui.plain() = page >= Page.Files && shown != null && online == null && crop == null && renaming == null && known == null &&
    settings == null && link == null && episodes == null && busy == null && !asking && failed.isEmpty()

@Composable
private fun Tagsmith(ui: Ui, model: Model) {
    // Nothing shows that it plays when the app isn't seen. (Turning the phone is no reason.)
    val activity = LocalActivity.current
    LifecycleEventEffect(Lifecycle.Event.ON_STOP) { if (activity?.isChangingConfigurations != true) model.player.pause() }
    LifecycleEventEffect(Lifecycle.Event.ON_START) { model.returned() }

    BoxWithConstraints(Modifier.fillMaxSize().windowInsetsPadding(WindowInsets.safeDrawing).imePadding()) {
        // By the window, not the kind of device: a phone on its side has two panes.
        val formWidth = if (maxWidth >= 1400.dp || maxWidth in 840.dp..<1000.dp) 390.dp else 340.dp
        val namesWidth = if (maxWidth >= 1400.dp) 290.dp else 240.dp
        val panes = if (maxWidth >= 1000.dp) 3 else if (maxWidth >= 680.dp) 2 else 1
        // With the form beside the list there is no page of its own for it.
        val page = if (panes > 1 && ui.page == Page.Edit) Page.Files else ui.page
        BackHandler(page != Page.Start) { if (page != ui.page) model.backToStart() else model.back() }

        val shown = ui.shown
        val online = ui.online
        val full = Modifier.fillMaxSize()
        if (ui.crop != null) {
            BackHandler { model.closeCrop() }
            CropPage(ui.crop, model, full)
        } else if (ui.renaming != null) {
            BackHandler { model.closeRename() }
            RenamePage(ui.renaming, model, full)
        } else if (ui.known != null) {
            BackHandler { model.closeKnown() }
            KnownPage(ui.known, ui.checking, if (ui.shown == null) null else ui.folder?.name, model, full)
        } else if (ui.settings != null) {
            BackHandler { model.closeSettings() }
            SettingsPage(ui.settings, ui.look, ui, model, full)
        } else if (online != null) {
            BackHandler { model.backFromCovers() }
            CoverPage(online, ui.type, model, Modifier.fillMaxSize())
        } else Column(full) {
            // Not over a file being edited.
            if (page != Page.Edit) ui.newVersion?.let {
                UpdateNotice(it, model, Modifier.align(Alignment.CenterHorizontally).padding(horizontal = 16.dp, vertical = 8.dp))
            }
            Box(Modifier.weight(1f)) {
                when (page) {
                    Page.Start -> StartPage(model)
                    Page.Folders -> FoldersPage(ui, model)
                    Page.Files -> if (shown != null) {
                        Row(Modifier.fillMaxSize()) {
                            if (panes == 3) {
                                NamesPane(shown, ui.fresh, model, Modifier.width(namesWidth).fillMaxHeight())
                                VerticalDivider()
                            }
                            FilesPage(ui, shown, model, panes, Modifier.weight(1f))
                            if (panes > 1) {
                                VerticalDivider()
                                EditPage(ui, shown, model, alone = false, Modifier.width(formWidth).fillMaxHeight())
                            }
                        }
                    }
                    Page.Edit -> if (shown != null) EditPage(ui, shown, model, alone = true, Modifier.fillMaxSize())
                }
            }
        }
        Notes(ui, model, Modifier.align(Alignment.BottomCenter).padding(bottom = 88.dp))
    }
    Dialogs(ui, model)
}

/** Short messages; after a save with a way to take it back. */
@Composable
private fun Notes(ui: Ui, model: Model, modifier: Modifier) {
    val host = remember { SnackbarHostState() }
    LaunchedEffect(ui.note) {
        val n = ui.note ?: return@LaunchedEffect
        val r = host.showSnackbar(n.text, if (n.undo) "Undo" else null, withDismissAction = true, duration = SnackbarDuration.Long)
        model.noteSeen()
        if (r == SnackbarResult.ActionPerformed) model.undo()
    }
    Box(modifier) { SnackbarHost(host) }
}
