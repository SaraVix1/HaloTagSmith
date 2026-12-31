package com.saravix.halotagsmith

import androidx.compose.foundation.background
import androidx.compose.foundation.horizontalScroll
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.heightIn
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.widthIn
import androidx.compose.foundation.lazy.LazyColumn
import androidx.compose.foundation.lazy.items
import androidx.compose.foundation.rememberScrollState
import androidx.compose.material3.FilterChip
import androidx.compose.material3.LinearProgressIndicator
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.unit.dp
import uniffi.tagsmith_ffi.FieldInfo
import uniffi.tagsmith_ffi.FileType
import uniffi.tagsmith_ffi.KnownName
import uniffi.tagsmith_ffi.NameState
import uniffi.tagsmith_ffi.Spelt

/** The names learnt from the folders opened. */
data class Known(
    val type: FileType,
    val field: String,
    val fields: List<FieldInfo> = emptyList(),
    val names: List<KnownName> = emptyList(),
    /** New names a check would look up. */
    val left: Int = 0,
    val found: List<Spelt> = emptyList(),
    /** Files in the open folder with a name spelt otherwise now. */
    val respell: Int = 0,
)

@Composable
fun KnownPage(k: Known, checking: Int?, folder: String?, model: Model, modifier: Modifier) = Box(modifier, Alignment.TopCenter) {
    var search by remember { mutableStateOf("") }
    val names = remember(k.names, search) { k.names.filter { it.name.contains(search.trim(), ignoreCase = true) } }
    val people = remember(k.names) { k.names.any { it.state != NameState.NEW } }
    LazyColumn(Modifier.widthIn(max = 640.dp).fillMaxSize()) {
        item { Head("Names", "Suggested while you type", model::closeKnown) }
        item {
            Column(Modifier.padding(horizontal = 16.dp), Arrangement.spacedBy(10.dp)) {
                if (checking != null) {
                    Text("Checking: ${k.left} of $checking left")
                    LinearProgressIndicator({ if (checking == 0) 1f else 1f - k.left.toFloat() / checking }, Modifier.fillMaxWidth())
                    Small("This can take a while: Wikipedia allows only about ten lookups a minute. You can go on working meanwhile, or stop and go on later.")
                    LineBtn("Stop", Modifier.fillMaxWidth(), onClick = model::stopCheck)
                } else {
                    Small("Every folder you open adds its names here. The button looks up the new names of people on Wikipedia, and for music also on MusicBrainz. Nothing is sent unless you press it.")
                    val what = if (k.left == 0) "No new names to check" else if (k.left == 1) "Check 1 new name online" else "Check ${k.left} new names online"
                    MainBtn(what, Modifier.fillMaxWidth(), Icons.Search, k.left > 0, model::checkNames)
                }
                if (k.found.isNotEmpty() || k.respell > 0) Found(k, folder, model)
                Row(Modifier.horizontalScroll(rememberScrollState()), Arrangement.spacedBy(8.dp)) {
                    FileType.entries.forEach { t -> Chip(t.label(), t == k.type) { model.knownOf(t) } }
                }
                Row(Modifier.horizontalScroll(rememberScrollState()), Arrangement.spacedBy(8.dp)) {
                    k.fields.forEach { f -> Chip(f.label, f.key == k.field) { model.knownOf(k.type, f.key) } }
                }
                SearchBox("Find a name", "", k.field, Modifier.padding(bottom = 6.dp)) { search = it }
            }
        }
        items(names) { n ->
            Row(Modifier.fillMaxWidth().padding(start = 20.dp, end = 8.dp), verticalAlignment = Alignment.CenterVertically) {
                Column(Modifier.weight(1f).padding(vertical = 6.dp)) {
                    Text(n.name)
                    val state = when (n.state) {
                        NameState.RIGHT -> "Right"
                        NameState.UNKNOWN -> "Not found online"
                        NameState.NEW -> if (k.found.any { it.name == n.name }) "Pick one above" else if (people) "Not checked" else null
                    }
                    if (state != null) Small(state)
                }
                IconBtn(Icons.Cross, "Take ${n.name} off this list", quiet) { model.forgetName(n.name) }
            }
        }
        if (names.isEmpty()) item { Text("No names here yet.", Modifier.padding(24.dp), color = quiet) }
    }
}

@Composable
private fun Found(k: Known, folder: String?, model: Model) =
    Column(Modifier.fillMaxWidth().background(MaterialTheme.colorScheme.primaryContainer, Round).padding(14.dp), Arrangement.spacedBy(8.dp)) {
        if (k.found.isNotEmpty()) Text("Written differently online", style = MaterialTheme.typography.titleSmall)
        k.found.take(20).forEach { s ->
            Row(verticalAlignment = Alignment.CenterVertically) {
                Text("${s.name} → ${s.online}", Modifier.weight(1f))
                IconBtn(Icons.Check, "Use ${s.online}", MaterialTheme.colorScheme.primary) { model.pickSpelling(s, true) }
                IconBtn(Icons.Cross, "Keep ${s.name}", quiet) { model.pickSpelling(s, false) }
            }
        }
        if (k.found.size > 20) Small("And ${k.found.size - 20} more.")
        if (k.respell > 0 && folder != null) {
            Small("Your picks aren't in the files yet.")
            MainBtn("Change in ${if (k.respell == 1) "1 file" else "${k.respell} files"} of $folder", Modifier.fillMaxWidth(), onClick = model::respell)
        }
    }

@Composable
private fun Small(text: String) = Text(text, color = quiet, style = MaterialTheme.typography.bodySmall)

@Composable
private fun Chip(label: String, on: Boolean, onClick: () -> Unit) = FilterChip(on, onClick, { Text(label) }, Modifier.heightIn(min = 48.dp))
