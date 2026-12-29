package com.saravix.halotagsmith

import androidx.compose.foundation.Image
import androidx.compose.foundation.background
import androidx.compose.foundation.clickable
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.BoxWithConstraints
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.PaddingValues
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.aspectRatio
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.layout.widthIn
import androidx.compose.foundation.lazy.LazyColumn
import androidx.compose.foundation.lazy.grid.GridCells
import androidx.compose.foundation.lazy.grid.GridItemSpan
import androidx.compose.foundation.lazy.grid.LazyVerticalGrid
import androidx.compose.foundation.lazy.grid.itemsIndexed
import androidx.compose.foundation.lazy.itemsIndexed
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.foundation.text.KeyboardActions
import androidx.compose.foundation.text.KeyboardOptions
import androidx.compose.material3.CircularProgressIndicator
import androidx.compose.material3.DropdownMenu
import androidx.compose.material3.DropdownMenuItem
import androidx.compose.material3.HorizontalDivider
import androidx.compose.material3.Icon
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.OutlinedTextField
import androidx.compose.material3.Text
import androidx.compose.material3.TextButton
import androidx.compose.runtime.Composable
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.produceState
import androidx.compose.runtime.remember
import androidx.compose.runtime.saveable.rememberSaveable
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.clip
import androidx.compose.ui.draw.rotate
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.graphics.ImageBitmap
import androidx.compose.ui.layout.ContentScale
import androidx.compose.ui.platform.LocalFocusManager
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.text.input.ImeAction
import androidx.compose.ui.text.input.KeyboardType
import androidx.compose.ui.text.input.PasswordVisualTransformation
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.ui.unit.dp
import uniffi.tagsmith_ffi.CoverChoice
import uniffi.tagsmith_ffi.CoverPicture
import uniffi.tagsmith_ffi.FileType
import uniffi.tagsmith_ffi.languages

/** Covers online: first which album, book or film is meant, then its pictures. */
@Composable
fun CoverPage(o: Online, type: FileType, model: Model, modifier: Modifier) = Box(modifier, Alignment.TopCenter) {
    Column(Modifier.widthIn(max = 840.dp).fillMaxSize()) {
        val chosen = o.chosen
        if (chosen != null) {
            val about = listOf(chosen.by, chosen.info).filter { it.isNotEmpty() }.joinToString(" · ")
            Head(chosen.title, about, model::backFromCovers)
            Problem(o)
            if (type == FileType.VIDEO && chosen.imdb.isNotEmpty()) ImdbId(o, chosen.imdb, model)
            Pictures(o, type, model)
        } else {
            Head(if (type == FileType.VIDEO) "Find a poster" else "Find a cover", "Online", model::backFromCovers)
            Choices(o, type, model)
        }
    }
}

@Composable
private fun Problem(o: Online) {
    o.problem?.let { Text(it, Modifier.padding(horizontal = 16.dp, vertical = 8.dp), color = MaterialTheme.colorScheme.error) }
}

@Composable
private fun SearchBoxes(o: Online, type: FileType, model: Model) = Column(Modifier.padding(horizontal = 16.dp), Arrangement.spacedBy(8.dp)) {
    val video = type == FileType.VIDEO
    var title by rememberSaveable { mutableStateOf(o.ask.title) }
    var by by rememberSaveable { mutableStateOf(o.ask.by) }
    var year by rememberSaveable { mutableStateOf(o.ask.year) }
    val focus = LocalFocusManager.current
    val find = { language: String ->
        focus.clearFocus()
        model.findCovers(o.ask.copy(title = title.trim(), by = by, year = year, language = language, allSources = false))
    }
    val keys = KeyboardActions(onSearch = { find(o.ask.language) })
    val words = KeyboardOptions(imeAction = ImeAction.Search)
    val numbers = KeyboardOptions(keyboardType = KeyboardType.Number, imeAction = ImeAction.Search)
    val what = when (type) {
        FileType.MUSIC -> "Album"
        FileType.AUDIOBOOKS -> "Book title"
        FileType.VIDEO -> "Movie or show"
    }
    OutlinedTextField(title, { title = it }, Modifier.fillMaxWidth(), label = { Text(what) }, singleLine = true, shape = Round, keyboardOptions = words, keyboardActions = keys)
    Row(horizontalArrangement = Arrangement.spacedBy(10.dp)) {
        OutlinedTextField(
            by, { by = it }, Modifier.weight(1f),
            label = { Text(o.ask.byLabel) }, singleLine = true, shape = Round,
            keyboardOptions = if (video) numbers else words, keyboardActions = keys,
        )
        if (!video) {
            OutlinedTextField(
                year, { t -> year = t.filter(Char::isDigit).take(4) }, Modifier.weight(.5f),
                label = { Text("Year") }, singleLine = true, shape = Round, keyboardOptions = numbers, keyboardActions = keys,
            )
        }
    }
    Row(horizontalArrangement = Arrangement.spacedBy(10.dp)) {
        var open by remember { mutableStateOf(false) }
        Box(Modifier.weight(1f)) {
            LineBtn(o.ask.language, Modifier.fillMaxWidth(), Icons.Down) { open = true }
            DropdownMenu(open, { open = false }) {
                languages().forEach { l -> DropdownMenuItem({ Text(l) }, { open = false; find(l) }) }
            }
        }
        MainBtn("Search", Modifier.weight(1f), Icons.Search, title.isNotBlank() && !o.searching) { find(o.ask.language) }
    }
    if (video) TmdbKey(o.haveKey, model)
}

/** The user's own key for TMDB. */
@Composable
private fun TmdbKey(have: Boolean, model: Model) {
    if (have) {
        Row(verticalAlignment = Alignment.CenterVertically) {
            Text(
                "Your TMDB key is used. This product uses the TMDB API but is not endorsed or certified by TMDB.",
                Modifier.weight(1f), color = quiet, style = MaterialTheme.typography.bodySmall,
            )
            TextButton({ model.useKey("") }) { Text("Remove key") }
        }
        return
    }
    var open by rememberSaveable { mutableStateOf(false) }
    Row(Modifier.fillMaxWidth().clickable { open = !open }.padding(vertical = 10.dp), verticalAlignment = Alignment.CenterVertically) {
        Text("Larger posters with a free TMDB key", Modifier.weight(1f), color = quiet)
        Icon(Icons.Down, null, Modifier.size(18.dp).rotate(if (open) 180f else 0f), quiet)
    }
    if (!open) return
    // (Not kept over a restart, as other typing is: it is a secret.)
    var key by remember { mutableStateOf("") }
    Text("Make one at themoviedb.org (Settings, API) and paste it here.", color = quiet, style = MaterialTheme.typography.bodySmall)
    Row(verticalAlignment = Alignment.CenterVertically) {
        OutlinedTextField(
            key, { key = it }, Modifier.weight(1f), label = { Text("TMDB key") }, singleLine = true, shape = Round,
            visualTransformation = PasswordVisualTransformation(), keyboardOptions = KeyboardOptions(keyboardType = KeyboardType.Password),
        )
        TextButton({ model.useKey(key) }, enabled = key.isNotBlank()) { Text("Use") }
    }
}

@Composable
private fun Choices(o: Online, type: FileType, model: Model) {
    // The boxes scroll away too: a phone on its side has no room for both.
    LazyColumn(Modifier.fillMaxSize(), contentPadding = PaddingValues(bottom = 8.dp)) {
        item {
            SearchBoxes(o, type, model)
            Problem(o)
            if (o.searching) Middle { CircularProgressIndicator(Modifier.size(28.dp)) }
        }
        val a = o.answer ?: return@LazyColumn
        itemsIndexed(a.choices) { n, c ->
            if (n > 0) HorizontalDivider(Modifier.padding(horizontal = 16.dp), color = MaterialTheme.colorScheme.outlineVariant)
            Choice(c) { model.chooseCover(c) }
        }
        item {
            val tip = when {
                a.choices.isNotEmpty() && type == FileType.VIDEO -> "Tap the right one. Not there? Type its IMDb ID (tt and a number) as the name."
                a.choices.isNotEmpty() -> "Tap the right one to see its pictures."
                o.problem != null -> ""
                type == FileType.VIDEO -> "Nothing found. Try a shorter name, or its IMDb ID (tt and a number)."
                else -> "Nothing found. Try a shorter name."
            }
            Column(Modifier.padding(16.dp), Arrangement.spacedBy(12.dp)) {
                Text("$tip You can also paste the link of a picture as the name.".trim(), color = quiet, style = MaterialTheme.typography.bodyMedium)
                if (a.moreSources) LineBtn("Look in more places", Modifier.fillMaxWidth(), Icons.Search) { model.findCovers(o.ask.copy(allSources = true)) }
            }
        }
    }
}

@Composable
private fun Choice(c: CoverChoice, onClick: () -> Unit) = Row(
    Modifier.fillMaxWidth().clickable(onClick = onClick).padding(horizontal = 16.dp, vertical = 10.dp),
    Arrangement.spacedBy(12.dp),
    Alignment.CenterVertically,
) {
    Column(Modifier.weight(1f)) {
        Text(c.title, fontWeight = FontWeight.SemiBold, maxLines = 2, overflow = TextOverflow.Ellipsis)
        val about = listOf(c.by, c.info, c.imdb).filter { it.isNotEmpty() }.joinToString(" · ")
        if (about.isNotEmpty()) Text(about, color = quiet, style = MaterialTheme.typography.bodyMedium, maxLines = 2, overflow = TextOverflow.Ellipsis)
        Text(c.source, color = quiet, style = MaterialTheme.typography.bodySmall)
    }
    Icon(Icons.Down, null, Modifier.size(18.dp).rotate(-90f), quiet)
}

/** To keep in the comments and, if the settings say so, in the file name for Jellyfin. */
@Composable
private fun ImdbId(o: Online, id: String, model: Model) = Column(Modifier.padding(horizontal = 16.dp, vertical = 4.dp), Arrangement.spacedBy(8.dp)) {
    Row(verticalAlignment = Alignment.CenterVertically) {
        Text("IMDb ID  $id", Modifier.weight(1f), fontWeight = FontWeight.SemiBold)
        IconBtn(Icons.Copy, "Copy the IMDb ID", quiet) { model.copy(id) }
    }
    val now = o.imdb ?: return@Column
    val what = when {
        now.kept && now.renames -> "It is in the comments and the file name. Saved when you press Save."
        now.kept -> "It is in the comments. Saved when you press Save."
        else -> "Says which one this is when several have the same name."
    }
    Text(what, color = quiet, style = MaterialTheme.typography.bodyMedium)
    if (!now.kept) LineBtn(if (now.renames) "Keep in comments and file name" else "Keep in comments", Modifier.fillMaxWidth(), Icons.Titles) { model.keepImdb(id) }
}

@Composable
private fun Pictures(o: Online, type: FileType, model: Model) = BoxWithConstraints(Modifier.fillMaxSize()) {
    // Two or three pictures to a line of a phone, twice that on a tablet.
    val columns = if (maxWidth >= 600.dp) 12 else 6
    val (wide, tall) = o.pictures.partition { it.wide }
    val both = wide.isNotEmpty() && tall.isNotEmpty()
    LazyVerticalGrid(
        GridCells.Fixed(columns), Modifier.fillMaxSize(), contentPadding = PaddingValues(16.dp),
        verticalArrangement = Arrangement.spacedBy(10.dp), horizontalArrangement = Arrangement.spacedBy(10.dp),
    ) {
        for ((label, these) in listOf("Vertical" to tall, "Horizontal" to wide)) {
            if (both) item(span = { GridItemSpan(maxLineSpan) }) { Text(label, color = quiet) }
            val span = if (these === tall && type != FileType.MUSIC) 2 else 3
            val shape = if (these === wide) 16f / 9 else if (type == FileType.MUSIC) 1f else 2f / 3
            itemsIndexed(these, span = { _, _ -> GridItemSpan(span) }) { n, p ->
                Picture(p, "Picture ${n + 1}", o.picking, shape, model)
            }
        }
        item(span = { GridItemSpan(maxLineSpan) }) {
            Text("Tap a picture to use it. It is saved when you press Save.", color = quiet, style = MaterialTheme.typography.bodyMedium)
        }
    }
}

@Composable
private fun Picture(p: CoverPicture, label: String, picking: CoverPicture?, shape: Float, model: Model) {
    // Null while it loads.
    val loaded by produceState<Result<ImageBitmap?>?>(null, p.thumb) { value = Result.success(model.onlineThumbs.load(p.thumb)) }
    val picture = loaded?.getOrNull()
    Box(
        Modifier
            .fillMaxWidth()
            .aspectRatio(shape)
            .clip(RoundedCornerShape(10.dp))
            .background(MaterialTheme.colorScheme.surfaceVariant)
            .clickable(enabled = picture != null && picking == null) { model.usePicture(p) },
        Alignment.Center,
    ) {
        when {
            picture != null -> Image(picture, label, Modifier.fillMaxSize(), contentScale = ContentScale.Fit)
            loaded != null -> Text("No picture", color = quiet, style = MaterialTheme.typography.bodySmall)
            else -> CircularProgressIndicator(Modifier.size(22.dp))
        }
        if (picking == p) Box(Modifier.fillMaxSize().background(Color.Black.copy(alpha = .55f)), Alignment.Center) { CircularProgressIndicator(Modifier.size(28.dp), Color.White) }
    }
}

@Composable
private fun Middle(content: @Composable () -> Unit) = Box(Modifier.fillMaxWidth().padding(40.dp), Alignment.Center) { content() }
