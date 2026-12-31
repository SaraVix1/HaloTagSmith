package com.saravix.halotagsmith

import androidx.compose.foundation.background
import androidx.compose.foundation.clickable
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
import androidx.compose.foundation.layout.widthIn
import androidx.compose.foundation.rememberScrollState
import androidx.compose.foundation.selection.selectable
import androidx.compose.foundation.selection.toggleable
import androidx.compose.foundation.verticalScroll
import androidx.compose.material3.Checkbox
import androidx.compose.material3.DropdownMenu
import androidx.compose.material3.DropdownMenuItem
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.OutlinedTextField
import androidx.compose.material3.RadioButton
import androidx.compose.material3.Switch
import androidx.compose.material3.Text
import androidx.compose.material3.TextButton
import androidx.compose.runtime.Composable
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.semantics.Role
import androidx.compose.ui.text.input.PasswordVisualTransformation
import androidx.compose.ui.unit.dp
import uniffi.tagsmith_ffi.FileType
import uniffi.tagsmith_ffi.Options
import uniffi.tagsmith_ffi.languages
import uniffi.tagsmith_ffi.thisVersion

enum class Look(val label: String) { System("Same as the phone"), Light("Light"), Dark("Dark") }

/** The options, and how many folders of each type were opened before. */
data class Settings(val options: Options, val folders: Map<FileType, Int>)

@Composable
fun SettingsPage(s: Settings, look: Look, ui: Ui, model: Model, modifier: Modifier) = Box(modifier, Alignment.TopCenter) {
    val o = s.options
    var resetting by remember { mutableStateOf(false) }
    Column(Modifier.widthIn(max = 640.dp).fillMaxSize()) {
        Head("Settings", "Used at once and kept", model::closeSettings)
        Column(Modifier.weight(1f).verticalScroll(rememberScrollState()).padding(horizontal = 16.dp), Arrangement.spacedBy(8.dp)) {
            Section("Appearance") {
                Look.entries.forEach { l -> Choice(l.label, l == look) { model.useLook(l) } }
            }
            Section("Names", "Artists, composers, genres and other fields that hold several names.") {
                Text("Names are separated by", Modifier.padding(top = 4.dp))
                Quiet("In your files and as you type. The semicolon always does. A slash splits names like AC/DC, the word \"and\" those like Earth, Wind and Fire.")
                val (own, usual) = o.splits.partition { it.own }
                usual.chunked(2).forEach { two ->
                    Row {
                        two.forEach { x ->
                            val fixed = x.text == ";"
                            Row(
                                Modifier.weight(1f).heightIn(min = 48.dp).toggleable(x.on, enabled = !fixed, role = Role.Checkbox) { model.setSplit(x.text, it) },
                                verticalAlignment = Alignment.CenterVertically,
                            ) {
                                Checkbox(x.on, null, enabled = !fixed)
                                Text("${x.label}  ${x.text}", Modifier.padding(start = 8.dp))
                            }
                        }
                        if (two.size == 1) Spacer(Modifier.weight(1f))
                    }
                }
                own.forEach { x ->
                    Row(verticalAlignment = Alignment.CenterVertically) {
                        Text(x.text, Modifier.weight(1f).padding(start = 12.dp))
                        IconBtn(Icons.Cross, "Remove ${x.text}", quiet) { model.setSplit(x.text, false) }
                    }
                }
                var typed by remember { mutableStateOf("") }
                var problem by remember { mutableStateOf<String?>(null) }
                Row(horizontalArrangement = Arrangement.spacedBy(8.dp), verticalAlignment = Alignment.CenterVertically) {
                    OutlinedTextField(
                        typed,
                        { typed = it; problem = null },
                        Modifier.weight(1f),
                        label = { Text("Your own, such as feat.") },
                        isError = problem != null,
                        singleLine = true,
                        shape = Round,
                    )
                    LineBtn("Add", enabled = typed.isNotBlank()) { model.setSplit(typed, true) { problem = it; if (it == null) typed = "" } }
                }
                problem?.let { Text(it, color = MaterialTheme.colorScheme.error, style = MaterialTheme.typography.bodySmall) }
                Pick("Written between names", "Most players split names at a semicolon.", o.joiners.find { it.text == o.nameSeparator }?.label ?: o.nameSeparator, o.joiners.map { it.label }) { n ->
                    model.setOptions(o.copy(nameSeparator = o.joiners[n].text))
                }
                OnOff("Tidy the other names of a file you save", "Its other name fields are written the same way too, though you didn't change them.", o.tidyNames) {
                    model.setOptions(o.copy(tidyNames = it))
                }
                OnOff("Suggest names while typing", "Names from the folders you opened, each only in its own field.", o.nameHints) { model.setOptions(o.copy(nameHints = it)) }
            }
            Section("Suggestions") {
                OnOff("Point out tags that look wrong", "Spelling, names written in different ways, track names without the video's title.", o.showSuggestions) {
                    model.setOptions(o.copy(showSuggestions = it))
                }
            }
            Section("Saving") {
                Text("Videos", Modifier.padding(top = 4.dp))
                Choice("Directly", o.videoDirect, "Only the tags are written, in the video itself: fast, no extra space.") { model.setOptions(o.copy(videoDirect = true)) }
                Choice("Through a copy", !o.videoDirect, "A copy is written, checked, then replaces the video. Safest, but needs room for the copy.") { model.setOptions(o.copy(videoDirect = false)) }
                OnOff("Mend damaged files", "Junk that other programs left around the sound is cut off while saving. The sound isn't changed.", o.mend) { model.setOptions(o.copy(mend = it)) }
            }
            Section("Online") {
                val all = remember { languages() }
                Pick("Language of covers", "Which country's store and posters are searched first.", o.coverLanguage, all) { model.setOptions(o.copy(coverLanguage = all[it])) }
                OnOff("IMDb ID in the file name too", "The ID you keep goes into the comments. With this on, a movie's file name gets it as well, the way Jellyfin reads it: Movie [imdbid-tt0093603].", o.imdbInName) {
                    model.setOptions(o.copy(imdbInName = it))
                }
                Text("TMDB key", Modifier.padding(top = 4.dp))
                if (o.tmdbKey.isEmpty()) {
                    Quiet("For large posters of nearly every movie: make a free key at themoviedb.org (Settings, API).")
                    var key by remember { mutableStateOf("") }
                    Row(horizontalArrangement = Arrangement.spacedBy(8.dp), verticalAlignment = Alignment.CenterVertically) {
                        OutlinedTextField(key, { key = it }, Modifier.weight(1f), label = { Text("TMDB key") }, singleLine = true, shape = Round, visualTransformation = PasswordVisualTransformation())
                        LineBtn("Use", enabled = key.isNotBlank()) { model.setOptions(o.copy(tmdbKey = key.trim())) }
                    }
                } else {
                    Quiet("Your key is used. This product uses the TMDB API but is not endorsed or certified by TMDB.")
                    LineBtn("Remove key") { model.setOptions(o.copy(tmdbKey = "")) }
                }
            }
            Section("Folders opened before", "The folders themselves stay.") {
                FileType.entries.forEach { t ->
                    val n = s.folders[t] ?: 0
                    Row(Modifier.fillMaxWidth(), verticalAlignment = Alignment.CenterVertically) {
                        Text(t.label(), Modifier.weight(1f))
                        Text(if (n == 0) "None" else if (n == 1) "1 folder" else "$n folders", Modifier.padding(end = 8.dp), color = quiet)
                        TextButton({ model.forgetAll(t) }, enabled = n > 0) { Text("Clear") }
                    }
                }
            }
            if (model.updatesItself) Section("Updates", "New versions come from Tagsmith's page on GitHub. Nothing about you or your files is sent.") {
                OnOff("Look for new versions", "When Tagsmith starts, at most once a day. Nothing is installed before you say so.", o.lookForUpdates) {
                    model.setOptions(o.copy(lookForUpdates = it))
                }
                OnOff("Offer previews too", "Versions for testing, before they are stable.", o.previewUpdates) { model.setOptions(o.copy(previewUpdates = it)) }
                Row(Modifier.padding(bottom = 6.dp), Arrangement.spacedBy(12.dp), Alignment.CenterVertically) {
                    LineBtn("Check now", enabled = !ui.looking) { model.lookForUpdate(asked = true) }
                    val said = if (ui.looking) "Looking…" else ui.looked
                    if (said != null) Quiet(said)
                }
                ui.newVersion?.let { UpdateNotice(it, model) }
            }
            Section("About") {
                Text("Halo Tagsmith ${thisVersion()}")
                Quiet("Edits the tags of music, audiobooks and videos.")
            }
            LineBtn(if (resetting) "Tap again to reset" else "Reset to defaults", Modifier.fillMaxWidth().padding(vertical = 16.dp), Icons.Undo) {
                if (resetting) model.resetOptions()
                resetting = !resetting
            }
        }
    }
}

@Composable
private fun Quiet(text: String) = Text(text, color = quiet, style = MaterialTheme.typography.bodySmall)

@Composable
private fun Section(title: String, about: String? = null, content: @Composable ColumnScope.() -> Unit) {
    Text(title, Modifier.padding(top = 14.dp), style = MaterialTheme.typography.titleMedium)
    if (about != null) Quiet(about)
    Column(Modifier.fillMaxWidth().background(MaterialTheme.colorScheme.surfaceVariant, Round).padding(horizontal = 14.dp, vertical = 8.dp), Arrangement.spacedBy(6.dp), content = content)
}

@Composable
private fun Choice(label: String, on: Boolean, about: String? = null, onClick: () -> Unit) =
    Row(Modifier.fillMaxWidth().selectable(on, role = Role.RadioButton, onClick = onClick).heightIn(min = 48.dp), Arrangement.spacedBy(10.dp), Alignment.CenterVertically) {
        RadioButton(on, null)
        Column {
            Text(label)
            if (about != null) Quiet(about)
        }
    }

@Composable
private fun OnOff(label: String, about: String, on: Boolean, onChange: (Boolean) -> Unit) =
    Row(Modifier.fillMaxWidth().toggleable(on, role = Role.Switch, onValueChange = onChange).padding(vertical = 6.dp), Arrangement.spacedBy(12.dp), Alignment.CenterVertically) {
        Column(Modifier.weight(1f)) {
            Text(label)
            Quiet(about)
        }
        Switch(on, null)
    }

@Composable
private fun Pick(label: String, about: String, now: String, all: List<String>, onPick: (Int) -> Unit) = Box(Modifier.fillMaxWidth()) {
    var open by remember { mutableStateOf(false) }
    Column(Modifier.fillMaxWidth().clickable { open = true }.padding(vertical = 6.dp)) {
        Text(label)
        Text(now, color = MaterialTheme.colorScheme.primary)
        Quiet(about)
    }
    DropdownMenu(open, { open = false }) {
        all.forEachIndexed { n, a -> DropdownMenuItem({ Text(a) }, { open = false; onPick(n) }) }
    }
}
