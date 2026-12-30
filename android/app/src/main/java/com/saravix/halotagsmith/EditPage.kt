package com.saravix.halotagsmith

import android.net.Uri
import androidx.activity.compose.LocalActivity
import androidx.activity.compose.rememberLauncherForActivityResult
import androidx.activity.result.PickVisualMediaRequest
import androidx.activity.result.contract.ActivityResultContracts.PickVisualMedia
import androidx.compose.foundation.ExperimentalFoundationApi
import androidx.compose.foundation.Image
import androidx.compose.foundation.background
import androidx.compose.foundation.border
import androidx.compose.foundation.clickable
import androidx.compose.foundation.draganddrop.dragAndDropTarget
import androidx.compose.foundation.horizontalScroll
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.ColumnScope
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.Spacer
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.heightIn
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.layout.width
import androidx.compose.foundation.layout.widthIn
import androidx.compose.foundation.relocation.BringIntoViewRequester
import androidx.compose.foundation.relocation.bringIntoViewRequester
import androidx.compose.foundation.rememberScrollState
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.foundation.text.KeyboardOptions
import androidx.compose.foundation.verticalScroll
import androidx.compose.material3.HorizontalDivider
import androidx.compose.material3.Icon
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.OutlinedTextField
import androidx.compose.material3.SuggestionChip
import androidx.compose.material3.Switch
import androidx.compose.material3.Text
import androidx.compose.material3.TextButton
import androidx.compose.runtime.Composable
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.saveable.rememberSaveable
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draganddrop.DragAndDropEvent
import androidx.compose.ui.draganddrop.DragAndDropTarget
import androidx.compose.ui.draganddrop.mimeTypes
import androidx.compose.ui.draganddrop.toAndroidDragEvent
import androidx.compose.ui.draw.clip
import androidx.compose.ui.draw.rotate
import androidx.compose.ui.focus.onFocusChanged
import androidx.compose.ui.graphics.asImageBitmap
import androidx.compose.ui.layout.ContentScale
import androidx.compose.ui.text.input.KeyboardType
import androidx.compose.ui.unit.dp
import androidx.compose.ui.window.Dialog
import androidx.compose.ui.window.DialogProperties
import androidx.lifecycle.compose.collectAsStateWithLifecycle
import uniffi.tagsmith_ffi.EpisodeTitles
import uniffi.tagsmith_ffi.FileType
import uniffi.tagsmith_ffi.FormField
import uniffi.tagsmith_ffi.Hint

@Composable
fun EditPage(ui: Ui, shown: Shown, model: Model, alone: Boolean, modifier: Modifier) = Box(modifier, Alignment.TopCenter) {
    val form = shown.form
    val many = shown.overview.selected.toInt()
    val type = shown.overview.fileType
    if (form == null) {
        Text("Select files to edit their tags.", Modifier.align(Alignment.Center).padding(24.dp), color = quiet)
        return@Box
    }
    var more by rememberSaveable { mutableStateOf(false) }
    val playing by model.player.now.collectAsStateWithLifecycle()
    Column(Modifier.widthIn(max = 640.dp).fillMaxSize()) {
        val one = shown.files.singleOrNull { it.selected }
        Head("Edit tags", if (one != null) one.fileName else "${songs(many, type)} selected", if (alone) model::back else null) {
            // (Beside the list, that has the button.)
            val o = shown.overview
            if (alone && o.undo != null && !o.unsaved) IconBtn(Icons.Undo, "Undo: ${o.undo}", onClick = model::undo)
        }
        Column(Modifier.weight(1f).verticalScroll(rememberScrollState()).padding(horizontal = 16.dp), Arrangement.spacedBy(12.dp)) {
            val first = shown.files.firstOrNull { it.selected && it.problem == null }
            if (type != FileType.VIDEO && first != null) PlayerBar(playing, first.path, model, name = many > 1)
            Cover(ui, shown, model)
            Hints(shown.hints, model)
            // Videos go by their file names, as in the list.
            val video = type == FileType.VIDEO
            if (video) form.fileName?.let { FileName(shown, it, ui.fresh, model) }
            form.suggested?.let { LineBtn(it, Modifier.fillMaxWidth(), Icons.Film, onClick = { model.planEpisodes(EpisodeTitles.SHOW, true) }) }
            // Where the title is for one file.
            if (many > 1) Titles(shown, playing, ui.fresh, model)
            Fields(form.main.filter { !it.perFile }, ui.fresh, model, form.titleFromFileName)
            LineBtn(if (more) "Fewer fields" else "More fields", Modifier.fillMaxWidth(), Icons.Down) { more = !more }
            if (more) Fields(form.more.filter { !it.perFile }, ui.fresh, model)
            if (!video) form.fileName?.let { FileName(shown, it, ui.fresh, model) }
            if (shown.tracks.isNotEmpty()) Tracks(shown, ui.fresh, model)
            Box(Modifier.size(8.dp))
        }
        HorizontalDivider(color = MaterialTheme.colorScheme.outlineVariant)
        Row(Modifier.padding(horizontal = 16.dp, vertical = 12.dp), Arrangement.spacedBy(10.dp)) {
            val unsaved = shown.overview.unsaved
            LineBtn("Discard", Modifier.heightIn(min = 52.dp), enabled = unsaved, onClick = model::discard)
            // What can't be saved yet counts none: Save then says why.
            val n = shown.saveCount
            MainBtn(if (n > 0) "Save ${songs(n, type)}" else "Save", Modifier.weight(1f), Icons.Check, unsaved, model::save)
        }
    }
}

@Composable
private fun Cover(ui: Ui, shown: Shown, model: Model) = Column(Modifier.takesPictures(model::setCover), Arrangement.spacedBy(8.dp)) {
    var large by remember { mutableStateOf(false) }
    val pick = rememberLauncherForActivityResult(PickVisualMedia()) { it?.let(model::setCover) }
    Row(horizontalArrangement = Arrangement.spacedBy(16.dp), verticalAlignment = Alignment.CenterVertically) {
        val c = ui.cover
        val data = c?.picture
        val picture = remember(data) { data?.let { decode(it, 400) }?.asImageBitmap() }
        val shape = RoundedCornerShape(14.dp)
        if (picture != null) {
            Image(picture, "Cover", Modifier.size(116.dp).clip(shape).clickable(onClickLabel = "Show it large") { large = true }.background(MaterialTheme.colorScheme.surfaceVariant), contentScale = ContentScale.Fit)
        } else {
            Box(Modifier.size(116.dp).background(MaterialTheme.colorScheme.surfaceVariant, shape), Alignment.Center) { Text("No cover", color = quiet) }
        }
        Column(Modifier.weight(1f), Arrangement.spacedBy(8.dp)) {
            if (c?.differs == true) Text("The files have different covers.", style = MaterialTheme.typography.bodySmall, color = quiet)
            Row(horizontalArrangement = Arrangement.spacedBy(8.dp)) {
                ToolBtn(Icons.Search, "Find online", Modifier.weight(1f), onClick = model::openCovers)
                ToolBtn(Icons.Link, "From a link", Modifier.weight(1f), onClick = model::openLink)
                ToolBtn(Icons.Image, "Choose a picture", Modifier.weight(1f)) { pick.launch(PickVisualMediaRequest(PickVisualMedia.ImageOnly)) }
            }
            Row(horizontalArrangement = Arrangement.spacedBy(8.dp)) {
                // (Different covers have no one picture to crop.)
                ToolBtn(Icons.Crop, "Crop", Modifier.weight(1f), data != null && (c.isNew || !c.differs), model::openCrop)
                if (c?.isNew == true) {
                    ToolBtn(Icons.Undo, "Put the old cover back", Modifier.weight(1f), onClick = model::revertCover)
                } else {
                    ToolBtn(Icons.Trash, "Remove", Modifier.weight(1f), data != null || c?.differs == true, model::removeCover)
                }
                Spacer(Modifier.weight(1f))
            }
        }
    }
    if (large) ui.cover?.picture?.let { Large(it) { large = false } }
    val mates = shown.form?.albumMates?.toInt() ?: 0
    if (ui.cover?.isNew == true && mates > 0) {
        Switched("Also for the $mates others of the album", shown.form?.wholeAlbum == true, model::coverForAlbum)
    }
}

/** The cover as large as the screen; a tap closes it. */
@Composable
private fun Large(data: ByteArray, onClose: () -> Unit) = Dialog(onClose, DialogProperties(usePlatformDefaultWidth = false)) {
    val picture = remember(data) { decode(data, 1600)?.asImageBitmap() }
    Box(Modifier.fillMaxSize().clickable(onClickLabel = "Close", onClick = onClose), Alignment.Center) {
        if (picture != null) Image(picture, "Cover, large", Modifier.fillMaxSize().padding(16.dp), contentScale = ContentScale.Fit)
    }
}

/** A picture dragged here from another app, in split screen. */
@OptIn(ExperimentalFoundationApi::class)
@Composable
private fun Modifier.takesPictures(use: (Uri) -> Unit): Modifier {
    val activity = LocalActivity.current
    val target = remember(activity) {
        object : DragAndDropTarget {
            override fun onDrop(event: DragAndDropEvent): Boolean {
                val e = event.toAndroidDragEvent()
                val picture = (0 until (e.clipData?.itemCount ?: 0)).firstNotNullOfOrNull { e.clipData.getItemAt(it).uri } ?: return false
                activity?.requestDragAndDropPermissions(e)
                use(picture)
                return true
            }
        }
    }
    return dragAndDropTarget({ e -> e.mimeTypes().any { it.startsWith("image/") } }, target)
}

@Composable
private fun Switched(what: String, on: Boolean, onChange: (Boolean) -> Unit) =
    Row(Modifier.fillMaxWidth().clickable { onChange(!on) }.heightIn(min = 48.dp), Arrangement.spacedBy(12.dp), Alignment.CenterVertically) {
        Text(what, Modifier.weight(1f))
        Switch(on, onChange)
    }

@Composable
private fun Hints(hints: List<Hint>, model: Model) {
    if (hints.isEmpty()) return
    val c = MaterialTheme.colorScheme
    Column(Modifier.fillMaxWidth().background(c.primaryContainer, RoundedCornerShape(14.dp)).padding(start = 14.dp, end = 6.dp, top = 4.dp, bottom = 4.dp)) {
        Row(verticalAlignment = Alignment.CenterVertically) {
            Icon(Icons.Bulb, null, Modifier.size(22.dp), c.primary)
            Text("Suggestions", Modifier.weight(1f).padding(12.dp), style = MaterialTheme.typography.titleSmall)
            if (hints.size > 1) TextButton({ model.accept(hints.map { it.id }) }) { Text("Use all") }
        }
        hints.forEach { h ->
            Row(verticalAlignment = Alignment.CenterVertically) {
                Column(Modifier.weight(1f).padding(vertical = 6.dp)) {
                    Text("${h.label}: ${h.from.ifEmpty { "empty" }} → ${h.to.ifEmpty { "empty" }}")
                    Text(h.why, style = MaterialTheme.typography.bodySmall, color = quiet)
                }
                IconBtn(Icons.Check, "Use ${h.to.ifEmpty { "empty" }}", c.primary) { model.accept(listOf(h.id)) }
                IconBtn(Icons.Cross, "It's right as it is", quiet) { model.keepAsIs(h.id) }
            }
        }
    }
}

/** Year and other short numbers share a line with what follows them. */
@Composable
private fun Fields(all: List<FormField>, fresh: Int, model: Model, fileTitle: String? = null) {
    var i = 0
    while (i < all.size) {
        val f = all[i]
        val next = all.getOrNull(i + 1)
        if (f.field.isNumber && next != null) {
            Row(horizontalArrangement = Arrangement.spacedBy(10.dp)) {
                FieldBox(f, fresh, model, Modifier.weight(if (next.field.isNumber) 1f else .7f))
                FieldBox(next, fresh, model, Modifier.weight(1f))
            }
            i += 2
        } else {
            FieldBox(f, fresh, model, Modifier.fillMaxWidth(), fileTitle.takeIf { f.field.key == "Title" })
            i++
        }
    }
}

@Composable
private fun FieldBox(f: FormField, fresh: Int, model: Model, modifier: Modifier, fileTitle: String? = null) = Column(modifier) {
    val key = f.field.key
    var text by remember(fresh, key) { mutableStateOf(f.text) }
    var typing by remember { mutableStateOf(false) }
    var hints by remember(fresh, key) { mutableStateOf(emptyList<String>()) }
    LaunchedEffect(text, typing) { hints = if (typing && text.isNotEmpty()) model.nameHints(key, text) else emptyList() }
    OutlinedTextField(
        text,
        { text = it; model.type(key, it) },
        Modifier.fillMaxWidth().onFocusChanged { typing = it.isFocused },
        label = { Text(f.field.label, maxLines = 1) },
        placeholder = { if (f.differs) Text("Different in each file", maxLines = 1) },
        supportingText = if (f.differs && !typing) ({ Text("Different in each file") }) else null,
        trailingIcon = if (!f.edited && !typing && fileTitle == null) null else ({
            Row {
                if (fileTitle != null) IconBtn(Icons.File, "Same as the file name", quiet) { model.useText(key, fileTitle) }
                if (f.edited) {
                    IconBtn(Icons.Undo, "Put ${f.field.label} back", quiet) { model.revert(key) }
                } else if (typing && (text.isNotEmpty() || f.differs)) {
                    IconBtn(Icons.Cross, "Clear ${f.field.label}", quiet) { model.clear(key) }
                }
            }
        }),
        keyboardOptions = KeyboardOptions(keyboardType = if (f.field.isNumber) KeyboardType.Number else KeyboardType.Text),
        singleLine = key != "Description" && key != "Comment",
        maxLines = 6,
        shape = Round,
    )
    if (hints.isNotEmpty()) {
        // The keyboard would hide them.
        val sight = remember { BringIntoViewRequester() }
        LaunchedEffect(hints) { sight.bringIntoView() }
        Row(Modifier.bringIntoViewRequester(sight).horizontalScroll(rememberScrollState()), Arrangement.spacedBy(8.dp)) {
            hints.forEach { h -> SuggestionChip({ model.takeHint(key, text, h) }, { Text(h) }, Modifier.heightIn(min = 48.dp)) }
        }
    }
}

@Composable
private fun Block(title: String, content: @Composable ColumnScope.() -> Unit) =
    Column(verticalArrangement = Arrangement.spacedBy(8.dp)) {
        Text(title, Modifier.padding(top = 12.dp), style = MaterialTheme.typography.titleSmall)
        content()
    }

/** A title and number for each of the files; folded up, as there may be many. */
@Composable
private fun Titles(shown: Shown, playing: Playing?, fresh: Int, model: Model) = Column(verticalArrangement = Arrangement.spacedBy(8.dp)) {
    var open by rememberSaveable { mutableStateOf(false) }
    Row(
        Modifier
            .fillMaxWidth()
            .clip(Round)
            .border(1.dp, MaterialTheme.colorScheme.outline, Round)
            .clickable(onClickLabel = if (open) "Hide the titles" else "Show the titles") { open = !open }
            .heightIn(min = 56.dp)
            .padding(horizontal = 16.dp),
        verticalAlignment = Alignment.CenterVertically,
    ) {
        Column(Modifier.weight(1f).padding(vertical = 8.dp)) {
            Text(if (shown.overview.fileType == FileType.VIDEO) "Titles and episodes" else "Titles and numbers")
            val edited = shown.titles.count { it.titleEdited || it.numberEdited }
            val sub = if (edited > 0) "$edited changed" else "One for each file"
            Text(sub, style = MaterialTheme.typography.bodySmall, color = if (edited > 0) MaterialTheme.colorScheme.primary else quiet)
        }
        Icon(Icons.Down, null, Modifier.size(20.dp).rotate(if (open) 180f else 0f), quiet)
    }
    if (!open) return@Column
    shown.titles.forEach { t ->
        Row(horizontalArrangement = Arrangement.spacedBy(8.dp), verticalAlignment = Alignment.CenterVertically) {
            var number by remember(fresh, t.path) { mutableStateOf(t.number) }
            var title by remember(fresh, t.path) { mutableStateOf(t.title) }
            OutlinedTextField(
                number,
                { number = it; model.typeNumber(t.path, it) },
                Modifier.width(72.dp),
                label = { Text(if (shown.overview.fileType == FileType.VIDEO) "Ep." else "No.") },
                keyboardOptions = KeyboardOptions(keyboardType = KeyboardType.Number),
                singleLine = true,
                shape = Round,
            )
            OutlinedTextField(
                title,
                { title = it; model.typeTitle(t.path, it) },
                Modifier.weight(1f),
                label = { Text(t.fileName, maxLines = 1) },
                singleLine = true,
                shape = Round,
            )
            if (shown.overview.fileType != FileType.VIDEO) PlayBtn(playing, t.path, model)
        }
    }
    val left = shown.overview.selected.toInt() - shown.titles.size
    if (left > 0) Text("And $left more. Select fewer to see them.", color = quiet)
    LineBtn("Number in this order", Modifier.fillMaxWidth(), onClick = model::numberInOrder)
    HorizontalDivider(Modifier.padding(vertical = 4.dp), color = MaterialTheme.colorScheme.outlineVariant)
}

@Composable
private fun FileName(shown: Shown, name: String, fresh: Int, model: Model) {
    var text by remember(fresh) { mutableStateOf(name) }
    val title = shown.form?.fileNameFromTitle
    OutlinedTextField(
        text,
        { text = it; model.typeFileName(it) },
        Modifier.fillMaxWidth(),
        label = { Text("File name") },
        trailingIcon = if (title == null) null else ({ IconBtn(Icons.Letter, "Same as the title", quiet) { model.useFileName(title) } }),
        singleLine = true,
        shape = Round,
    )
}

@Composable
private fun Tracks(shown: Shown, fresh: Int, model: Model) = Block("Video, audio and subtitle tracks") {
    if ((shown.form?.tracksFollowing ?: 0u) > 0u) {
        Switched("Change the title in the track names too", shown.form?.tracksFollow == true, model::followTitle)
    }
    shown.tracks.forEach { t ->
        // Until typed in, it is core's: it may follow the title being typed.
        var typed by remember(fresh, t.id) { mutableStateOf<String?>(null) }
        OutlinedTextField(
            typed ?: t.name,
            { typed = it; model.typeTrack(t.id, it) },
            Modifier.fillMaxWidth(),
            label = { Text(listOf(t.label, t.language, t.codec).filter { it.isNotEmpty() }.joinToString(" · "), maxLines = 1) },
            supportingText = if (t.differs) ({ Text("Different in each file") }) else null,
            singleLine = true,
            shape = Round,
        )
    }
}
