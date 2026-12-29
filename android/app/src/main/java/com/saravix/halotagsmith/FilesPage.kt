package com.saravix.halotagsmith

import androidx.compose.foundation.Image
import androidx.compose.foundation.background
import androidx.compose.foundation.clickable
import androidx.compose.foundation.combinedClickable
import androidx.compose.foundation.gestures.detectHorizontalDragGestures
import androidx.compose.foundation.gestures.detectTapGestures
import androidx.compose.foundation.horizontalScroll
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.BoxWithConstraints
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.fillMaxHeight
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.heightIn
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.lazy.LazyColumn
import androidx.compose.foundation.lazy.items
import androidx.compose.foundation.lazy.itemsIndexed
import androidx.compose.foundation.rememberScrollState
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.material3.DropdownMenu
import androidx.compose.material3.DropdownMenuItem
import androidx.compose.material3.ExperimentalMaterial3Api
import androidx.compose.material3.FilterChip
import androidx.compose.material3.HorizontalDivider
import androidx.compose.material3.Icon
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.ModalBottomSheet
import androidx.compose.material3.OutlinedTextField
import androidx.compose.material3.SuggestionChip
import androidx.compose.material3.Text
import androidx.compose.material3.VerticalDivider
import androidx.compose.material3.rememberModalBottomSheetState
import androidx.compose.runtime.Composable
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.MutableState
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableIntStateOf
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.produceState
import androidx.compose.runtime.remember
import androidx.compose.runtime.saveable.rememberSaveable
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.clip
import androidx.compose.ui.input.pointer.pointerInput
import androidx.compose.ui.layout.ContentScale
import androidx.compose.ui.layout.onSizeChanged
import androidx.compose.ui.semantics.Role
import androidx.compose.ui.semantics.selected
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.ui.unit.dp
import androidx.lifecycle.compose.collectAsStateWithLifecycle
import uniffi.tagsmith_ffi.ColumnInfo
import uniffi.tagsmith_ffi.FileRow
import uniffi.tagsmith_ffi.FileType
import uniffi.tagsmith_ffi.SameTag

@OptIn(ExperimentalMaterial3Api::class)
@Composable
fun FilesPage(ui: Ui, shown: Shown, model: Model, panes: Int, modifier: Modifier) {
    val o = shown.overview
    val all = when (o.fileType) {
        FileType.MUSIC -> o.music
        FileType.AUDIOBOOKS -> o.audiobooks
        FileType.VIDEO -> o.videos
    }.toInt()
    var filtering by rememberSaveable { mutableStateOf(false) }
    Column(modifier.fillMaxHeight()) {
        val count = if (o.shown.toInt() == all) songs(all, o.fileType) else "${o.shown} of ${songs(all, o.fileType)}"
        Head(ui.folder?.name ?: o.fileType.label(), count, model::back) {
            if (o.undo != null) IconBtn(Icons.Undo, "Undo: ${o.undo}", onClick = model::undo)
            More(shown, model, panes)
        }
        // (The box keeps what is typed in it; a new folder starts it anew.)
        SearchBox("Search", o.query, listOf(o.folder, o.query.isEmpty()), Modifier.padding(horizontal = 16.dp), model::search)
        Row(Modifier.horizontalScroll(rememberScrollState()).padding(horizontal = 16.dp, vertical = 4.dp), Arrangement.spacedBy(8.dp)) {
            // Beside the list of names only what is in use is of interest.
            val used = shown.filters.associateBy { it.field.key }
            shown.filterFields.filter { panes < 3 || it.key in used }.forEach { f ->
                val names = used[f.key]?.names
                FilterChip(
                    selected = names != null,
                    onClick = {
                        model.filterBy(f.key)
                        filtering = panes < 3
                    },
                    label = {
                        val one = names?.singleOrNull()?.ifEmpty { "none" }
                        Text(if (names == null) f.label else "${f.label}: ${one ?: names.size}", maxLines = 1)
                    },
                    trailingIcon = { Icon(Icons.Down, null, Modifier.size(16.dp)) },
                    modifier = Modifier.heightIn(min = 48.dp),
                )
            }
        }
        BoxWithConstraints(Modifier.weight(1f)) {
            // A table where its columns have room.
            val table = maxWidth >= 560.dp
            val widths = remember(shown.columns) { mutableStateOf(shown.columns.map { if (it.fieldKey == "Track") maxOf(it.width, 2.2f) else it.width }) }
            Column {
                if (table) TableHead(shown, widths, model)
                LazyColumn(Modifier.weight(1f)) {
                    itemsIndexed(shown.files, key = { _, f -> f.path }) { n, f -> FileLine(n, f, o.fileType, model, if (table) widths.value else null) }
                    if (shown.files.isEmpty()) item {
                        val why = if (all == 0) "There are no ${songs(2, o.fileType).drop(2)} in this folder." else "Nothing matches. Clear the search or the filters."
                        Text(why, Modifier.padding(24.dp), color = quiet)
                    }
                }
            }
        }
        val playing by model.player.now.collectAsStateWithLifecycle()
        if (panes == 1) playing?.let { PlayerBar(it, it.path, model, Modifier.padding(horizontal = 8.dp), name = true) }
        if (panes == 1 && o.selected > 0u) {
            HorizontalDivider(color = MaterialTheme.colorScheme.outlineVariant)
            Row(Modifier.padding(start = 8.dp, end = 16.dp, top = 10.dp, bottom = 12.dp), Arrangement.spacedBy(8.dp), Alignment.CenterVertically) {
                IconBtn(Icons.Cross, "Select nothing", onClick = model::selectNone)
                Text("${o.selected} selected", Modifier.weight(1f), style = MaterialTheme.typography.titleSmall)
                MainBtn("Edit tags", onClick = model::edit)
            }
        }
    }
    if (filtering && panes < 3) {
        ModalBottomSheet({ filtering = false }, sheetState = rememberModalBottomSheetState(skipPartiallyExpanded = true)) {
            NamesPane(shown, ui.fresh, model, Modifier.fillMaxHeight(.9f), fields = false) { filtering = false }
        }
    }
}

/** What is needed now and then. */
@Composable
private fun More(shown: Shown, model: Model, panes: Int) = Box {
    var open by remember { mutableStateOf(false) }
    var sorting by remember { mutableStateOf(false) }
    val o = shown.overview
    IconBtn(Icons.Dots, "More") { open = true; sorting = false }
    DropdownMenu(open, { open = false }) {
        if (sorting) {
            val by = o.sorting
            val fields = listOf("Title" to "Title") + shown.filterFields.filter { it.key != "Title" }.map { it.key to it.label }
            DropdownMenuItem({ Text(if (by == null) "File name  ↑" else "File name") }, { model.sortByName() })
            fields.forEach { (key, label) ->
                val mark = if (by?.field == key) if (by.down) "  ↓" else "  ↑" else ""
                DropdownMenuItem({ Text(label + mark) }, { model.sortBy(key) })
            }
        } else {
            DropdownMenuItem({ Text("Select all") }, { open = false; model.selectAll() })
            DropdownMenuItem({ Text("Select nothing") }, { open = false; model.selectNone() }, enabled = o.selected > 0u)
            DropdownMenuItem({ Text("Sort by…") }, { sorting = true })
            if (panes == 3) DropdownMenuItem({ Text("Reset the columns") }, { open = false; model.setColumns(emptyList()) })
            if (o.fileType == FileType.AUDIOBOOKS) {
                DropdownMenuItem({ Text(if (o.selected > 0u) "Rename the selected files…" else "Rename files…") }, { open = false; model.openRename() }, enabled = o.shown > 0u)
            }
            DropdownMenuItem({ Text("Look for new files") }, { open = false; model.refresh() })
            HorizontalDivider()
            FileType.entries.filter { it != o.fileType }.forEach { t ->
                DropdownMenuItem({ Text("Show ${t.label().lowercase()}") }, { open = false; model.setType(t) })
            }
            HorizontalDivider()
            DropdownMenuItem({ Text("Names") }, { open = false; model.openKnown() })
            DropdownMenuItem({ Text("Settings") }, { open = false; model.openSettings() })
        }
    }
}

@Composable
private fun FileLine(n: Int, f: FileRow, type: FileType, model: Model, widths: List<Float>?) {
    // Videos go by their file names: the title inside is often something else.
    val video = type == FileType.VIDEO
    val name = if (video) f.fileName else f.title.ifEmpty { f.fileName }
    val back = if (f.selected) MaterialTheme.colorScheme.primaryContainer else MaterialTheme.colorScheme.surface
    var menu by remember { mutableStateOf(false) }
    Row(
        Modifier
            .fillMaxWidth()
            .background(back)
            .combinedClickable(
                role = Role.Checkbox,
                onLongClickLabel = "Select up to here",
                onLongClick = { model.toggle(n, true) },
            ) { model.toggle(n, false) }
            .semantics { selected = f.selected }
            .padding(start = 16.dp, end = 4.dp, top = 7.dp, bottom = 7.dp),
        Arrangement.spacedBy(12.dp),
        Alignment.CenterVertically,
    ) {
        Tick(f.selected)
        Thumb(f, type, model)
        if (widths != null && f.problem == null) Cells(f, widths, Modifier.weight(1f)) else Column(Modifier.weight(1f)) {
            Text(name, fontWeight = FontWeight.SemiBold, maxLines = if (video) 2 else 1, overflow = TextOverflow.Ellipsis)
            val about = if (video) listOf(episode(f), f.artist, f.title) else listOf(f.artist, f.album)
            val sub = if (f.problem != null) "Damaged: tap ⋮ to see why" else about.filter { it.isNotEmpty() }.joinToString(" · ")
            val colour = if (f.problem != null) MaterialTheme.colorScheme.error else quiet
            Text(sub.ifEmpty { if (video) "No title" else f.fileName }, style = MaterialTheme.typography.bodySmall, color = colour, maxLines = 1, overflow = TextOverflow.Ellipsis)
        }
        Box {
            IconBtn(Icons.Dots, "Actions for $name", quiet) { menu = true }
            DropdownMenu(menu, { menu = false }) { FileMenu(f, type, model) { menu = false } }
        }
    }
}

private const val GRIP = 12

/** What a row has beside its columns: the tick, the cover and the menu. */
private val BEFORE = 16.dp + 24.dp + 12.dp + 46.dp + 12.dp
private val AFTER = 12.dp + 48.dp + 4.dp

@Composable
private fun Cells(f: FileRow, widths: List<Float>, modifier: Modifier) = Row(modifier, verticalAlignment = Alignment.CenterVertically) {
    f.cells.zip(widths).forEachIndexed { n, (text, w) ->
        Text(text, Modifier.weight(w).padding(end = if (n < widths.lastIndex) GRIP.dp else 0.dp), style = MaterialTheme.typography.bodyMedium, maxLines = 1, overflow = TextOverflow.Ellipsis)
    }
}

/** Tap a name to sort; drag the line after it to make it wider. */
@Composable
private fun TableHead(shown: Shown, widths: MutableState<List<Float>>, model: Model) = Column {
    Row(Modifier.fillMaxWidth().padding(start = BEFORE, end = AFTER).heightIn(min = 48.dp), verticalAlignment = Alignment.CenterVertically) {
        var room by remember { mutableIntStateOf(1) }
        val by = shown.overview.sorting
        Row(Modifier.weight(1f).onSizeChanged { room = it.width.coerceAtLeast(1) }, verticalAlignment = Alignment.CenterVertically) {
            shown.columns.forEachIndexed { n, c ->
                Row(Modifier.weight(widths.value.getOrElse(n) { c.width }), verticalAlignment = Alignment.CenterVertically) {
                    val mark = if (by != null && by.field == c.fieldKey) if (by.down) " ↓" else " ↑" else ""
                    val sort = { if (c.fieldKey.isEmpty()) model.sortByName() else model.sortBy(c.fieldKey) }
                    Text(c.label + mark, Modifier.weight(1f).clickable(onClickLabel = "Sort by ${c.label}", onClick = sort).padding(vertical = 12.dp), style = MaterialTheme.typography.titleSmall, maxLines = 1, overflow = TextOverflow.Ellipsis)
                    if (n < shown.columns.lastIndex) Box(Modifier.size(GRIP.dp, 48.dp).pullsColumn(n, shown.columns, widths, { room }, model), Alignment.Center) {
                        VerticalDivider(Modifier.heightIn(max = 18.dp), color = MaterialTheme.colorScheme.outline)
                    }
                }
            }
        }
    }
    HorizontalDivider(color = MaterialTheme.colorScheme.outlineVariant)
}

/** What one column gains, the next one gives. Two taps put all back. */
@Composable
private fun Modifier.pullsColumn(n: Int, columns: List<ColumnInfo>, widths: MutableState<List<Float>>, room: () -> Int, model: Model) = this
    .pointerInput(columns) { detectTapGestures(onDoubleTap = { model.setColumns(emptyList()) }) }
    .pointerInput(columns) {
        detectHorizontalDragGestures(onDragEnd = { model.setColumns(widths.value) }) { change, by ->
            change.consume()
            val w = widths.value
            val scale = room() / w.sum()
            val least = minOf(40.dp.toPx() / scale, w[n], w[n + 1])
            val d = (by / scale).coerceIn(least - w[n], w[n + 1] - least)
            widths.value = w.toMutableList().also { it[n] += d; it[n + 1] -= d }
        }
    }

/** "S1 E2" */
private fun episode(f: FileRow) =
    listOf("S" to f.season, "E" to f.number).filter { it.second.isNotEmpty() }.joinToString(" ") { it.first + it.second }

@Composable
private fun FileMenu(f: FileRow, type: FileType, model: Model, close: () -> Unit) {
    val same by produceState(emptyList<SameTag>(), f.path) { value = model.sharedTags(f.path) }
    Text(f.fileName, Modifier.padding(horizontal = 12.dp, vertical = 8.dp), color = quiet, style = MaterialTheme.typography.bodySmall)
    f.problem?.let { Text(it, Modifier.padding(horizontal = 12.dp, vertical = 8.dp).size(width = 260.dp, height = androidx.compose.ui.unit.Dp.Unspecified)) }
    if (f.repairable) DropdownMenuItem({ Text("Repair") }, { close(); model.repair(f.path) })
    if (f.problem == null) DropdownMenuItem({ Text("Edit only this") }, { close(); model.selectOnly(f.path, model::edit) })
    if (type != FileType.VIDEO && f.problem == null) DropdownMenuItem({ Text("Play") }, { close(); model.playOnly(f.path) })
    same.forEach { t ->
        DropdownMenuItem({ Text("Same ${t.field.label.lowercase()}: ${t.value}", maxLines = 1, overflow = TextOverflow.Ellipsis) }, { close(); model.selectSame(t) })
    }
}

@Composable
private fun Thumb(f: FileRow, type: FileType, model: Model) {
    var picture by remember(f.path) { mutableStateOf(model.thumbs.now(f.path)) }
    // (Size too: a save changes it, or its cover.)
    LaunchedEffect(f) { if (f.problem == null) picture = model.thumbs.load(f.path) }
    val shape = RoundedCornerShape(8.dp)
    val p = picture
    if (p != null) {
        Image(p, null, Modifier.size(46.dp).clip(shape), contentScale = ContentScale.Crop)
    } else {
        Box(Modifier.size(46.dp).background(MaterialTheme.colorScheme.surfaceVariant, shape), Alignment.Center) {
            Icon(type.icon(), null, Modifier.size(20.dp), quiet)
        }
    }
}

/** The names of one field, to filter by and to rename. */
@Composable
fun NamesPane(shown: Shown, fresh: Int, model: Model, modifier: Modifier, fields: Boolean = true, onRename: () -> Unit = {}) {
    val l = shown.names
    val ticked = shown.filters.find { it.field.key == l.field.key }?.names?.size ?: 0
    Column(modifier) {
        if (fields) {
            var open by remember { mutableStateOf(false) }
            Box(Modifier.padding(start = 16.dp, end = 16.dp, top = 12.dp)) {
                LineBtn("Filter by: ${l.field.label}", Modifier.fillMaxWidth(), Icons.Down) { open = true }
                DropdownMenu(open, { open = false }) {
                    shown.filterFields.forEach { f -> DropdownMenuItem({ Text(f.label) }, { open = false; model.filterBy(f.key) }) }
                }
            }
        } else {
            Text(l.field.label, Modifier.padding(horizontal = 20.dp), style = MaterialTheme.typography.titleLarge)
        }
        SearchBox("Search names", l.search, l.field.key, Modifier.padding(horizontal = 16.dp, vertical = 10.dp), model::findName)
        LazyColumn(Modifier.weight(1f)) {
            items(l.names, key = { it.name }) { n ->
                Row(
                    Modifier
                        .fillMaxWidth()
                        .background(if (n.ticked) MaterialTheme.colorScheme.primaryContainer else androidx.compose.ui.graphics.Color.Transparent)
                        .combinedClickable(role = Role.Checkbox, onLongClickLabel = "Tick up to here", onLongClick = { model.tickName(n.name, true) }) { model.tickName(n.name) }
                        .semantics { selected = n.ticked }
                        .heightIn(min = 48.dp)
                        .padding(horizontal = 16.dp),
                    Arrangement.spacedBy(12.dp),
                    Alignment.CenterVertically,
                ) {
                    Tick(n.ticked)
                    Text(n.name.ifEmpty { "None" }, Modifier.weight(1f), if (n.name.isEmpty()) quiet else androidx.compose.ui.graphics.Color.Unspecified)
                    Text("${n.files}", style = MaterialTheme.typography.bodySmall, color = quiet)
                }
            }
        }
        if (ticked > 0) {
            HorizontalDivider(color = MaterialTheme.colorScheme.outlineVariant)
            Column(Modifier.padding(horizontal = 16.dp, vertical = 8.dp), Arrangement.spacedBy(8.dp)) {
                Row(verticalAlignment = Alignment.CenterVertically) {
                    Text("$ticked ticked", Modifier.weight(1f), style = MaterialTheme.typography.titleSmall, maxLines = 1)
                    IconBtn(Icons.Similar, "Tick similar names", onClick = model::tickSimilar)
                    IconBtn(Icons.Cross, "Clear the ticks") { model.dropFilter(l.field.key) }
                }
                var to by remember(fresh, l.field.key) { mutableStateOf(l.renameTo) }
                var typed by remember(fresh, l.field.key) { mutableStateOf(false) }
                OutlinedTextField(to, { to = it; typed = true; model.typeRename(it) }, Modifier.fillMaxWidth(), label = { Text("Rename to") }, singleLine = true, shape = Round)
                var hints by remember(fresh, l.field.key) { mutableStateOf(emptyList<String>()) }
                LaunchedEffect(to, typed) { hints = if (to.isEmpty() || !typed) emptyList() else model.nameHints(l.field.key, to) }
                if (hints.isNotEmpty()) Row(Modifier.horizontalScroll(rememberScrollState()), Arrangement.spacedBy(8.dp)) {
                    hints.forEach { h -> SuggestionChip({ model.completed(l.field.key, to, h) { to = it; typed = false; hints = emptyList(); model.typeRename(it) } }, { Text(h) }, Modifier.heightIn(min = 48.dp)) }
                }
                val many = l.renameFiles.toInt()
                MainBtn("Rename in ${songs(many, shown.overview.fileType)}", Modifier.fillMaxWidth(), enabled = many > 0) {
                    // What it says shows on the page below.
                    onRename()
                    model.renameNames()
                }
            }
        }
    }
}
