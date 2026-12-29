package com.saravix.halotagsmith

import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.width
import androidx.compose.foundation.layout.widthIn
import androidx.compose.foundation.lazy.LazyColumn
import androidx.compose.foundation.lazy.itemsIndexed
import androidx.compose.foundation.text.KeyboardOptions
import androidx.compose.material3.HorizontalDivider
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.OutlinedTextField
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.text.input.KeyboardType
import androidx.compose.ui.unit.dp
import uniffi.tagsmith_ffi.RenameView

/** Name and number the files of a book by one pattern. */
@Composable
fun RenamePage(r: RenameView, model: Model, modifier: Modifier) = Box(modifier, Alignment.TopCenter) {
    Column(Modifier.widthIn(max = 720.dp).fillMaxSize()) {
        val n = if (r.rows.size == 1) "1 file" else "${r.rows.size} files"
        Head("Rename files", n, model::closeRename)
        LazyColumn(Modifier.weight(1f).padding(horizontal = 16.dp), verticalArrangement = Arrangement.spacedBy(10.dp)) {
            item {
                var pattern by remember { mutableStateOf(r.pattern) }
                Column(verticalArrangement = Arrangement.spacedBy(6.dp)) {
                    OutlinedTextField(
                        pattern,
                        { pattern = it; model.renamePattern(it) },
                        Modifier.fillMaxWidth(),
                        label = { Text("New name, with # for each digit") },
                        placeholder = { Text("Chapter ###") },
                        singleLine = true,
                        shape = Round,
                    )
                    r.problem?.let { Bad(it) }
                    if (r.books > 1u) Bad("These files are from ${r.books} different books, but all get the same name.")
                    Text("The chapter title becomes the same as the new name, and the chapter number is saved too.", color = quiet, style = MaterialTheme.typography.bodySmall)
                }
            }
            itemsIndexed(r.rows, key = { _, f -> f.fileName }) { i, f ->
                Row(horizontalArrangement = Arrangement.spacedBy(10.dp), verticalAlignment = Alignment.CenterVertically) {
                    var number by remember { mutableStateOf(f.number) }
                    OutlinedTextField(
                        number,
                        { number = it; model.renameNumber(i, it) },
                        Modifier.width(84.dp),
                        label = { Text("No.") },
                        keyboardOptions = KeyboardOptions(keyboardType = KeyboardType.Number),
                        isError = f.problem != null,
                        singleLine = true,
                        shape = Round,
                    )
                    Column(Modifier.weight(1f)) {
                        if (f.problem != null) Bad(f.problem!!) else Text(f.newName, style = MaterialTheme.typography.titleSmall)
                        Text("Now: ${f.fileName}", color = quiet, style = MaterialTheme.typography.bodySmall)
                    }
                    IconBtn(Icons.Cross, "Leave ${f.fileName} as it is", quiet) { model.renameSkip(i) }
                }
            }
        }
        HorizontalDivider(color = MaterialTheme.colorScheme.outlineVariant)
        Column(Modifier.padding(horizontal = 16.dp, vertical = 12.dp), Arrangement.spacedBy(6.dp)) {
            val bad = r.rows.count { it.problem != null }
            if (bad > 0) Bad("$bad need another number, or leave them out with ×") else Text("Undo brings the old names and tags back.", color = quiet, style = MaterialTheme.typography.bodySmall)
            MainBtn("Rename $n", Modifier.fillMaxWidth(), Icons.Check, r.ready, model::renameFiles)
        }
    }
}

@Composable
private fun Bad(text: String) = Text(text, color = MaterialTheme.colorScheme.error, style = MaterialTheme.typography.bodySmall)
