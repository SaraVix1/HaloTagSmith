package com.saravix.halotagsmith

import android.content.ActivityNotFoundException
import android.net.Uri
import android.os.Environment
import android.provider.DocumentsContract
import androidx.activity.compose.rememberLauncherForActivityResult
import androidx.activity.result.contract.ActivityResultContracts.OpenDocumentTree
import androidx.compose.foundation.BorderStroke
import androidx.compose.foundation.Image
import androidx.compose.foundation.background
import androidx.compose.foundation.clickable
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.heightIn
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.layout.widthIn
import androidx.compose.foundation.rememberScrollState
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.foundation.verticalScroll
import androidx.compose.material3.HorizontalDivider
import androidx.compose.material3.Icon
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.Surface
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.graphics.vector.ImageVector
import androidx.compose.ui.res.painterResource
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.ui.unit.dp
import uniffi.tagsmith_ffi.FileType

fun FileType.label() = when (this) {
    FileType.MUSIC -> "Music"
    FileType.AUDIOBOOKS -> "Audiobooks"
    FileType.VIDEO -> "Video"
}

fun FileType.icon() = when (this) {
    FileType.MUSIC -> Icons.Music
    FileType.AUDIOBOOKS -> Icons.Book
    FileType.VIDEO -> Icons.Film
}

@Composable
fun StartPage(model: Model) = Box(Modifier.fillMaxSize(), Alignment.TopCenter) {
    Column(Modifier.widthIn(max = 560.dp).fillMaxSize().verticalScroll(rememberScrollState()).padding(horizontal = 20.dp)) {
        Row(Modifier.heightIn(min = 72.dp), verticalAlignment = Alignment.CenterVertically) {
            Image(painterResource(R.drawable.icon_foreground), null, Modifier.size(71.dp))
            Text("Halo Tagsmith", Modifier.weight(1f), style = MaterialTheme.typography.titleMedium)
            IconBtn(Icons.Person, "Names", onClick = model::openKnown)
            IconBtn(Icons.Sliders, "Settings", onClick = model::openSettings)
        }
        Text("What do you want to edit?", Modifier.padding(top = 72.dp, bottom = 24.dp), style = MaterialTheme.typography.headlineMedium)
        Column(verticalArrangement = Arrangement.spacedBy(14.dp)) {
            TypeCard(Icons.Music, "Music", "Songs and albums") { model.choose(FileType.MUSIC) }
            TypeCard(Icons.Book, "Audiobooks", "Books, chapters, file names") { model.choose(FileType.AUDIOBOOKS) }
            TypeCard(Icons.Film, "Video", "Movies, series, track names") { model.choose(FileType.VIDEO) }
        }
        Text("Changes are saved in the files themselves.", Modifier.padding(vertical = 28.dp), color = quiet)
    }
}

@Composable
private fun TypeCard(icon: ImageVector, title: String, what: String, onClick: () -> Unit) = Surface(
    onClick,
    Modifier.fillMaxWidth(),
    shape = RoundedCornerShape(16.dp),
    border = BorderStroke(1.dp, MaterialTheme.colorScheme.outlineVariant),
) {
    Row(Modifier.padding(20.dp), Arrangement.spacedBy(16.dp), Alignment.CenterVertically) {
        Box(Modifier.background(MaterialTheme.colorScheme.primaryContainer, RoundedCornerShape(14.dp)).padding(14.dp)) {
            Icon(icon, null, Modifier.size(28.dp), MaterialTheme.colorScheme.primary)
        }
        Column {
            Text(title, style = MaterialTheme.typography.titleMedium)
            Text(what, color = quiet)
        }
    }
}

@Composable
fun FoldersPage(ui: Ui, model: Model) {
    val pick = rememberLauncherForActivityResult(OpenDocumentTree()) { uri: Uri? -> uri?.let(model::picked) }
    val choose = {
        try {
            // Android doesn't let anyone pick the whole storage: start one below.
            val at = when (ui.type) {
                FileType.MUSIC -> Environment.DIRECTORY_MUSIC
                FileType.AUDIOBOOKS -> Environment.DIRECTORY_AUDIOBOOKS
                FileType.VIDEO -> Environment.DIRECTORY_MOVIES
            }
            pick.launch(DocumentsContract.buildDocumentUri("com.android.externalstorage.documents", "primary:$at"))
        } catch (_: ActivityNotFoundException) {
            model.noPicker()
        }
    }
    Box(Modifier.fillMaxSize(), Alignment.TopCenter) {
        Column(Modifier.widthIn(max = 560.dp).fillMaxSize()) {
            Head(ui.type.label(), "Choose a folder", model::back)
            Column(Modifier.weight(1f).verticalScroll(rememberScrollState()).padding(horizontal = 20.dp)) {
                if (ui.opened.isNotEmpty()) {
                    Text("Opened before", Modifier.padding(vertical = 8.dp), style = MaterialTheme.typography.titleSmall)
                }
                ui.opened.forEach { f ->
                    Row(Modifier.fillMaxWidth().clickable { model.open(f) }, Arrangement.spacedBy(14.dp), Alignment.CenterVertically) {
                        Icon(Icons.Folder, null, Modifier.size(24.dp), MaterialTheme.colorScheme.primary)
                        Column(Modifier.weight(1f).padding(vertical = 14.dp)) {
                            Text(f.name, style = MaterialTheme.typography.titleMedium, maxLines = 1, overflow = TextOverflow.Ellipsis)
                            Text(f.place, style = MaterialTheme.typography.bodySmall, color = quiet)
                        }
                        IconBtn(Icons.Cross, "Take ${f.name} off this list", quiet) { model.forget(f) }
                    }
                    HorizontalDivider(color = MaterialTheme.colorScheme.outlineVariant)
                }
                Column(
                    Modifier.padding(vertical = 20.dp).fillMaxWidth().background(MaterialTheme.colorScheme.surfaceVariant, RoundedCornerShape(14.dp)).padding(16.dp),
                    Arrangement.spacedBy(4.dp),
                ) {
                    Text("Why pick a folder?", style = MaterialTheme.typography.titleSmall)
                    Text("Android lets Tagsmith open only the folders you choose. You pick each one once.", color = quiet)
                }
            }
            MainBtn(
                if (ui.opened.isEmpty()) "Choose a folder" else "Choose another folder",
                Modifier.fillMaxWidth().padding(20.dp),
                Icons.Folder,
                onClick = choose,
            )
        }
    }
}
