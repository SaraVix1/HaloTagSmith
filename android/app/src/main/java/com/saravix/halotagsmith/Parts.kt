package com.saravix.halotagsmith

import androidx.compose.foundation.BorderStroke
import androidx.compose.ui.semantics.Role
import androidx.compose.material3.RadioButton
import androidx.compose.material3.HorizontalDivider
import androidx.compose.foundation.selection.selectable
import androidx.compose.foundation.background
import androidx.compose.foundation.border
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.PaddingValues
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.RowScope
import androidx.compose.foundation.layout.Spacer
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.heightIn
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.layout.width
import androidx.compose.foundation.lazy.LazyColumn
import androidx.compose.foundation.lazy.items
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.material3.AlertDialog
import androidx.compose.material3.Button
import androidx.compose.material3.CircularProgressIndicator
import androidx.compose.material3.Icon
import androidx.compose.material3.IconButton
import androidx.compose.material3.LinearProgressIndicator
import androidx.compose.material3.MaterialTheme
import androidx.compose.foundation.selection.toggleable
import androidx.compose.material3.Checkbox
import androidx.compose.material3.ExperimentalMaterial3Api
import androidx.compose.material3.OutlinedButton
import androidx.compose.material3.PlainTooltip
import androidx.compose.material3.TooltipAnchorPosition
import androidx.compose.material3.TooltipBox
import androidx.compose.material3.TooltipDefaults
import androidx.compose.material3.rememberTooltipState
import androidx.compose.material3.OutlinedTextField
import androidx.compose.foundation.text.KeyboardOptions
import androidx.compose.ui.text.input.KeyboardType
import androidx.compose.material3.Text
import androidx.compose.material3.TextButton
import androidx.compose.material3.TextField
import androidx.compose.material3.TextFieldDefaults
import androidx.compose.runtime.Composable
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.graphics.vector.ImageVector
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.ui.unit.dp
import androidx.compose.ui.window.Dialog
import androidx.compose.ui.window.DialogProperties

val Round = RoundedCornerShape(12.dp)
val quiet: Color @Composable get() = MaterialTheme.colorScheme.onSurfaceVariant

@Composable
fun IconBtn(icon: ImageVector, what: String, tint: Color = MaterialTheme.colorScheme.onSurface, enabled: Boolean = true, onClick: () -> Unit) =
    Named(what) {
        IconButton(onClick, Modifier.size(48.dp), enabled) {
            Icon(icon, what, Modifier.size(22.dp), if (enabled) tint else tint.copy(alpha = .35f))
        }
    }

/** A long press says what an icon does. */
@OptIn(ExperimentalMaterial3Api::class)
@Composable
private fun Named(what: String, content: @Composable () -> Unit) = TooltipBox(
    TooltipDefaults.rememberTooltipPositionProvider(TooltipAnchorPosition.Above),
    { PlainTooltip { Text(what) } },
    rememberTooltipState(),
    content = content,
)

/** One of several side by side, with a border to see where to tap. */
@Composable
fun ToolBtn(icon: ImageVector, what: String, modifier: Modifier = Modifier, enabled: Boolean = true, onClick: () -> Unit) = Box(modifier) {
    Named(what) {
        OutlinedButton(
            onClick,
            Modifier.fillMaxWidth().heightIn(min = 52.dp),
            enabled,
            Round,
            border = BorderStroke(1.dp, MaterialTheme.colorScheme.outlineVariant),
            contentPadding = PaddingValues(0.dp),
        ) { Icon(icon, what, Modifier.size(22.dp)) }
    }
}

@Composable
fun MainBtn(text: String, modifier: Modifier = Modifier, icon: ImageVector? = null, enabled: Boolean = true, onClick: () -> Unit) =
    Button(onClick, modifier.heightIn(min = 52.dp), enabled, Round) { Label(text, icon) }

@Composable
fun LineBtn(
    text: String,
    modifier: Modifier = Modifier,
    icon: ImageVector? = null,
    enabled: Boolean = true,
    onClick: () -> Unit,
) = OutlinedButton(
    onClick,
    modifier.heightIn(min = 48.dp),
    enabled,
    Round,
    border = BorderStroke(1.dp, MaterialTheme.colorScheme.outlineVariant),
    contentPadding = PaddingValues(horizontal = 14.dp),
) { Label(text, icon) }

@Composable
private fun RowScope.Label(text: String, icon: ImageVector?) {
    if (icon != null) {
        Icon(icon, null, Modifier.size(20.dp))
        Spacer(Modifier.width(8.dp))
    }
    Text(text, maxLines = 1, overflow = TextOverflow.Ellipsis)
}

/** The top of a page. */
@Composable
fun Head(title: String, sub: String? = null, onBack: (() -> Unit)?, buttons: @Composable RowScope.() -> Unit = {}) =
    Row(Modifier.fillMaxWidth().heightIn(min = 64.dp).padding(horizontal = 8.dp), verticalAlignment = Alignment.CenterVertically) {
        if (onBack != null) IconBtn(Icons.Back, "Back", onClick = onBack) else Spacer(Modifier.width(8.dp))
        Column(Modifier.weight(1f).padding(horizontal = 4.dp)) {
            Text(title, style = MaterialTheme.typography.titleLarge, maxLines = 1, overflow = TextOverflow.Ellipsis)
            if (sub != null) Text(sub, style = MaterialTheme.typography.bodySmall, color = quiet, maxLines = 1, overflow = TextOverflow.Ellipsis)
        }
        buttons()
    }

/**
 * What is typed here stays here and [onType] hears of it; [from] is taken over
 * only when [key] changes, so that a slow answer never undoes typing.
 */
@Composable
fun SearchBox(hint: String, from: String, key: Any?, modifier: Modifier = Modifier, onType: (String) -> Unit) {
    var text by remember(key) { mutableStateOf(from) }
    val type = { t: String -> text = t; onType(t) }
    TextField(
        text,
        type,
        modifier.fillMaxWidth(),
        placeholder = { Text(hint, maxLines = 1) },
        leadingIcon = { Icon(Icons.Search, null, Modifier.size(20.dp)) },
        trailingIcon = if (text.isEmpty()) null else ({ IconBtn(Icons.Cross, "Clear the search") { type("") } }),
        singleLine = true,
        shape = Round,
        colors = TextFieldDefaults.colors(
            focusedIndicatorColor = Color.Transparent,
            unfocusedIndicatorColor = Color.Transparent,
        ),
    )
}

/** A tick box that is drawn only: the whole row is what one taps. */
@Composable
fun Tick(on: Boolean) {
    val c = MaterialTheme.colorScheme
    val box = Modifier.size(24.dp)
    val shape = RoundedCornerShape(7.dp)
    Box(if (on) box.background(c.primary, shape) else box.border(2.dp, c.onSurfaceVariant, shape), Alignment.Center) {
        if (on) Icon(Icons.Check, null, Modifier.size(18.dp), c.onPrimary)
    }
}

fun songs(n: Int, type: uniffi.tagsmith_ffi.FileType): String {
    val one = when (type) {
        uniffi.tagsmith_ffi.FileType.MUSIC -> "song"
        uniffi.tagsmith_ffi.FileType.AUDIOBOOKS -> "file"
        uniffi.tagsmith_ffi.FileType.VIDEO -> "video"
    }
    return if (n == 1) "1 $one" else "$n ${one}s"
}

@Composable
fun Dialogs(ui: Ui, model: Model) {
    ui.busy?.let { b ->
        Dialog({}, DialogProperties(dismissOnBackPress = false, dismissOnClickOutside = false)) {
            Column(
                Modifier.background(MaterialTheme.colorScheme.surfaceContainerHigh, RoundedCornerShape(20.dp)).padding(24.dp).fillMaxWidth(),
                Arrangement.spacedBy(14.dp),
            ) {
                Text(b.label, style = MaterialTheme.typography.titleMedium)
                val at = b.at?.takeIf { it.total > 0u }
                val load = b.at?.takeIf { it.total == 0uL && it.bytesTotal > 0u }
                if (load != null) {
                    LinearProgressIndicator({ (load.bytes.toFloat() / load.bytesTotal.toFloat()).coerceIn(0f, 1f) }, Modifier.fillMaxWidth())
                    Text("%.1f of %.1f MB".format(load.bytes.toFloat() / 1e6f, load.bytesTotal.toFloat() / 1e6f), color = quiet)
                } else if (at == null) {
                    LinearProgressIndicator(Modifier.fillMaxWidth())
                    val found = b.at?.found ?: 0u
                    if (found > 0u) Text("%,d files found".format(found.toLong()), color = quiet)
                } else {
                    // A large file moves the bar by itself.
                    val part = if (at.bytesTotal > 0u) at.bytes.toFloat() / at.bytesTotal.toFloat() else 0f
                    LinearProgressIndicator({ ((at.done.toFloat() + part) / at.total.toFloat()).coerceIn(0f, 1f) }, Modifier.fillMaxWidth())
                    val percent = at.done * 100u / at.total
                    Text("%,d of %,d files · %d%%".format(at.done.toLong(), at.total.toLong(), percent.toLong()), color = quiet)
                }
                b.stop?.let { stop -> TextButton(stop, Modifier.align(Alignment.End)) { Text("Cancel") } }
            }
        }
    }
    ui.link?.let { l ->
        AlertDialog(
            onDismissRequest = model::closeLink,
            title = { Text("Cover from a link") },
            text = {
                Column(verticalArrangement = Arrangement.spacedBy(10.dp)) {
                    OutlinedTextField(
                        l.text,
                        model::typeLink,
                        Modifier.fillMaxWidth(),
                        enabled = !l.loading,
                        label = { Text("Link") },
                        placeholder = { Text("https://…") },
                        isError = l.problem != null,
                        keyboardOptions = KeyboardOptions(keyboardType = KeyboardType.Uri),
                        maxLines = 4,
                        shape = Round,
                    )
                    if (l.loading) LinearProgressIndicator(Modifier.fillMaxWidth())
                    val say = l.problem ?: "The link of a picture, or of a page that shows one. It is saved when you press Save."
                    Text(say, color = if (l.problem != null) MaterialTheme.colorScheme.error else quiet, style = MaterialTheme.typography.bodySmall)
                }
            },
            confirmButton = { TextButton(model::useLink, enabled = !l.loading && l.text.isNotBlank()) { Text("Use") } },
            dismissButton = { TextButton(model::closeLink) { Text("Cancel") } },
        )
    }
    ui.episodes?.let { e ->
        AlertDialog(
            onDismissRequest = model::leaveEpisodes,
            title = { Text("Suggested titles") },
            text = {
                Column(verticalArrangement = Arrangement.spacedBy(12.dp)) {
                    Column {
                        Text("Title", color = quiet, style = MaterialTheme.typography.bodySmall)
                        e.plan.titles.forEach { t ->
                            Row(
                                Modifier.fillMaxWidth().selectable(t.titles == e.titles, role = Role.RadioButton) { model.planEpisodes(t.titles, e.tracks) }.heightIn(min = 44.dp),
                                verticalAlignment = Alignment.CenterVertically,
                            ) {
                                RadioButton(t.titles == e.titles, null)
                                Text(t.label, Modifier.padding(start = 10.dp))
                            }
                        }
                        val can = e.titles != uniffi.tagsmith_ffi.EpisodeTitles.KEEP
                        Row(
                            Modifier.fillMaxWidth().toggleable(e.tracks && can, can, Role.Checkbox) { model.planEpisodes(e.titles, it) }.heightIn(min = 44.dp),
                            verticalAlignment = Alignment.CenterVertically,
                        ) {
                            Checkbox(e.tracks && can, null, enabled = can)
                            Text("In the track names too", Modifier.padding(start = 10.dp))
                        }
                    }
                    HorizontalDivider(color = MaterialTheme.colorScheme.outlineVariant)
                    LazyColumn(Modifier.weight(1f, fill = false), verticalArrangement = Arrangement.spacedBy(14.dp)) {
                        items(e.plan.rows) { EpisodeLine(it) }
                    }
                    Text("From the names of the files and folders. Nothing is saved until you press Save.", color = quiet, style = MaterialTheme.typography.bodySmall)
                }
            },
            confirmButton = { TextButton(model::useEpisodes) { Text("Fill in ${songs(e.plan.rows.size, uniffi.tagsmith_ffi.FileType.VIDEO)}") } },
            dismissButton = { TextButton(model::leaveEpisodes) { Text("Cancel") } },
        )
    }
    if (ui.asking) {
        AlertDialog(
            onDismissRequest = model::stay,
            title = { Text("Save your changes?") },
            text = { Text("They aren't in the files yet.") },
            confirmButton = { TextButton(model::saveAndGo) { Text("Save") } },
            dismissButton = {
                Row {
                    TextButton(model::stay) { Text("Keep editing") }
                    TextButton(model::discardAndGo) { Text("Discard", color = MaterialTheme.colorScheme.error) }
                }
            },
        )
    }
    if (ui.failed.isNotEmpty()) {
        AlertDialog(
            onDismissRequest = model::failedSeen,
            title = { Text(if (ui.failed.size == 1) "1 file wasn't saved" else "${ui.failed.size} files weren't saved") },
            text = {
                LazyColumn(verticalArrangement = Arrangement.spacedBy(14.dp)) {
                    items(ui.failed) { f ->
                        Column {
                            Text(f.fileName, style = MaterialTheme.typography.titleSmall)
                            Text(f.why, color = quiet)
                            if (f.repairable) TextButton({ model.failedSeen(); model.repair(f.path) }) { Text("Repair") }
                        }
                    }
                }
            },
            confirmButton = { TextButton(model::failedSeen) { Text("Close") } },
        )
    }
}

@Composable
private fun EpisodeLine(r: uniffi.tagsmith_ffi.EpisodeRow) = Column {
    val small = MaterialTheme.typography.bodySmall
    Text(r.fileName, color = quiet, style = small, maxLines = 1, overflow = TextOverflow.Ellipsis)
    Text(r.title.ifEmpty { "No title" }, style = MaterialTheme.typography.titleSmall)
    val about = listOf(r.show, if (r.season.isEmpty()) "" else "Season ${r.season}", if (r.episode.isEmpty()) "" else "Episode ${r.episode}", if (r.year.isEmpty()) "" else "Year ${r.year}")
    Text(about.filter { it.isNotEmpty() }.joinToString(" · "), style = small)
    if (r.tracks.isNotEmpty()) Text("Tracks: ${r.tracks.joinToString()}", color = quiet, style = small, maxLines = 2, overflow = TextOverflow.Ellipsis)
    if (r.title != r.oldTitle) Text(if (r.oldTitle.isEmpty()) "No title now" else "Now: ${r.oldTitle}", color = quiet, style = small)
}
