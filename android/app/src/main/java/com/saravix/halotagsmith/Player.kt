package com.saravix.halotagsmith

import android.content.BroadcastReceiver
import android.content.Context
import android.content.Intent
import android.content.IntentFilter
import android.media.AudioAttributes
import android.media.AudioFocusRequest
import android.media.AudioManager
import android.media.MediaPlayer
import android.net.Uri
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.padding
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.Slider
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.semantics.contentDescription
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.ui.unit.dp
import kotlinx.coroutines.delay
import kotlinx.coroutines.flow.MutableStateFlow
import kotlinx.coroutines.flow.StateFlow
import kotlinx.coroutines.flow.update

data class Playing(val path: String, val on: Boolean = false, val ready: Boolean = false, val length: Int = 0, val problem: String? = null)

/** One file at a time, to hear what is being edited. Used from the main thread. */
class Player(private val context: Context) {
    private val state = MutableStateFlow<Playing?>(null)
    val now: StateFlow<Playing?> = state
    private var media: MediaPlayer? = null
    private val audio = context.getSystemService(AudioManager::class.java)
    private val kind = AudioAttributes.Builder().setUsage(AudioAttributes.USAGE_MEDIA).setContentType(AudioAttributes.CONTENT_TYPE_MUSIC).build()
    private val focus = AudioFocusRequest.Builder(AudioManager.AUDIOFOCUS_GAIN).setAudioAttributes(kind)
        // Another app plays, or a call comes in.
        .setOnAudioFocusChangeListener { if (it < 0) pause() }.build()
    /** The headphones were pulled out. */
    private val unplugged = object : BroadcastReceiver() {
        override fun onReceive(c: Context, i: Intent) = pause()
    }

    init {
        context.registerReceiver(unplugged, IntentFilter(AudioManager.ACTION_AUDIO_BECOMING_NOISY), Context.RECEIVER_NOT_EXPORTED)
    }

    fun load(path: String, file: Uri, at: Int, play: Boolean) {
        stop()
        state.value = Playing(path)
        val m = MediaPlayer()
        media = m
        val failed = { state.value = Playing(path, problem = "This file can't be played here.") }
        m.setAudioAttributes(kind)
        m.setOnPreparedListener {
            if (at > 0) m.seekTo(at)
            state.value = Playing(path, ready = true, length = m.duration.coerceAtLeast(0))
            if (play) go()
        }
        m.setOnCompletionListener {
            m.seekTo(0)
            state.update { it?.copy(on = false) }
        }
        m.setOnErrorListener { _, _, _ -> failed(); true }
        try {
            m.setDataSource(context, file)
            m.prepareAsync()
        } catch (_: Exception) {
            failed()
        }
    }

    fun toggle() {
        if (state.value?.on == true) pause() else if (state.value?.ready == true) go()
    }

    private fun go() {
        if (audio.requestAudioFocus(focus) != AudioManager.AUDIOFOCUS_REQUEST_GRANTED) return
        media?.start()
        state.update { it?.copy(on = true) }
    }

    fun pause() {
        if (state.value?.on != true) return
        media?.pause()
        state.update { it?.copy(on = false) }
    }

    fun seek(ms: Int) {
        if (state.value?.ready == true) media?.seekTo(ms)
    }

    fun position(): Int = if (state.value?.ready == true) media?.currentPosition ?: 0 else 0

    /** Close the file. */
    fun stop() {
        media?.release()
        media = null
        audio.abandonAudioFocusRequest(focus)
        state.value = null
    }

    fun close() {
        stop()
        context.unregisterReceiver(unplugged)
    }
}

/** Play, pause, where it is. [first] plays when nothing is loaded. */
@Composable
fun PlayerBar(p: Playing?, first: String, model: Model, modifier: Modifier = Modifier, name: Boolean = false) = Column(modifier) {
    var at by remember(p?.path) { mutableStateOf(0) }
    var dragged by remember(p?.path) { mutableStateOf<Float?>(null) }
    LaunchedEffect(p) {
        at = model.player.position()
        while (p?.on == true) {
            delay(250)
            at = model.player.position()
        }
    }
    if (name && p != null) Text(p.path.fileName(), Modifier.padding(horizontal = 12.dp), color = quiet, style = MaterialTheme.typography.bodySmall, maxLines = 1, overflow = TextOverflow.Ellipsis)
    Row(Modifier.fillMaxWidth(), Arrangement.spacedBy(6.dp), Alignment.CenterVertically) {
        PlayBtn(p, p?.path ?: first, model)
        if (p?.ready == true && p.length > 0) {
            val shown = dragged ?: at.toFloat()
            Slider(
                shown.coerceIn(0f, p.length.toFloat()),
                { dragged = it },
                Modifier.weight(1f).semantics { contentDescription = "Position" },
                valueRange = 0f..p.length.toFloat(),
                onValueChangeFinished = {
                    dragged?.let { at = it.toInt(); model.player.seek(at) }
                    dragged = null
                },
            )
            Text("${clock(shown.toInt())} / ${clock(p.length)}", Modifier.padding(end = 8.dp), color = quiet, style = MaterialTheme.typography.bodySmall)
        } else {
            Text(p?.problem ?: "Listen", color = quiet)
        }
    }
}

@Composable
fun PlayBtn(p: Playing?, path: String, model: Model) {
    val on = p?.on == true && p.path == path
    IconBtn(if (on) Icons.Pause else Icons.Play, if (on) "Pause" else "Play ${path.fileName()}", MaterialTheme.colorScheme.primary) { model.listen(path) }
}

private fun clock(ms: Int): String {
    val s = ms / 1000
    val end = "%02d".format(s % 60)
    return if (s >= 3600) "${s / 3600}:${"%02d".format(s / 60 % 60)}:$end" else "${s / 60}:$end"
}
