package com.saravix.halotagsmith

import android.app.Application
import android.content.ClipData
import android.content.ClipboardManager
import android.net.Uri
import android.os.Build
import androidx.core.content.edit
import androidx.lifecycle.AndroidViewModel
import androidx.lifecycle.viewModelScope
import java.util.concurrent.Executors
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.Job
import kotlinx.coroutines.asCoroutineDispatcher
import kotlinx.coroutines.delay
import kotlinx.coroutines.flow.MutableStateFlow
import kotlinx.coroutines.flow.StateFlow
import kotlinx.coroutines.flow.update
import kotlinx.coroutines.launch
import kotlinx.coroutines.withContext
import uniffi.tagsmith_ffi.ColumnInfo
import uniffi.tagsmith_ffi.CoverAnswer
import uniffi.tagsmith_ffi.CoverChoice
import uniffi.tagsmith_ffi.CoverPicture
import uniffi.tagsmith_ffi.CoverSearch
import uniffi.tagsmith_ffi.CoverView
import uniffi.tagsmith_ffi.CropArea
import uniffi.tagsmith_ffi.CropShape
import uniffi.tagsmith_ffi.EpisodePlan
import uniffi.tagsmith_ffi.EpisodeTitles
import uniffi.tagsmith_ffi.FailedFile
import uniffi.tagsmith_ffi.FieldInfo
import uniffi.tagsmith_ffi.FileRow
import uniffi.tagsmith_ffi.FileType
import uniffi.tagsmith_ffi.Filter
import uniffi.tagsmith_ffi.Form
import uniffi.tagsmith_ffi.Hint
import uniffi.tagsmith_ffi.ImdbState
import uniffi.tagsmith_ffi.NamesList
import uniffi.tagsmith_ffi.NewVersion
import uniffi.tagsmith_ffi.Options
import uniffi.tagsmith_ffi.Overview
import uniffi.tagsmith_ffi.RenameView
import uniffi.tagsmith_ffi.SameTag
import uniffi.tagsmith_ffi.Saved
import uniffi.tagsmith_ffi.Session
import uniffi.tagsmith_ffi.Spelt
import uniffi.tagsmith_ffi.TitleRow
import uniffi.tagsmith_ffi.TrackRow
import uniffi.tagsmith_ffi.Trouble
import uniffi.tagsmith_ffi.Working

enum class Page { Start, Folders, Files, Edit }

/** Everything about the open folder that is on screen, taken at one moment. */
data class Shown(
    val overview: Overview,
    val files: List<FileRow>,
    val columns: List<ColumnInfo>,
    val names: NamesList,
    val filterFields: List<FieldInfo>,
    val filters: List<Filter>,
    /** Null = nothing selected. */
    val form: Form?,
    val titles: List<TitleRow>,
    val tracks: List<TrackRow>,
    val hints: List<Hint>,
    val saveCount: Int,
)

/** [stop]: ends it early, where that is possible. */
data class Busy(val label: String, val at: Working?, val stop: (() -> Unit)? = null)

/** The search for covers online. */
data class Online(
    val ask: CoverSearch,
    val haveKey: Boolean,
    val searching: Boolean = false,
    val answer: CoverAnswer? = null,
    val problem: String? = null,
    /** The album, book or film whose pictures are shown. */
    val chosen: CoverChoice? = null,
    val pictures: List<CoverPicture> = emptyList(),
    val picking: CoverPicture? = null,
    /** Whether the files have the chosen one's IMDb number. */
    val imdb: ImdbState? = null,
)

/** A cover from the link of a picture. */
data class Link(val text: String, val loading: Boolean = false, val problem: String? = null)

/** What the names of videos and their folders say, to be confirmed. */
data class Episodes(val titles: EpisodeTitles, val tracks: Boolean, val plan: EpisodePlan)

data class Note(val text: String, val undo: Boolean = false)

data class Ui(
    val page: Page = Page.Start,
    val type: FileType = FileType.MUSIC,
    val opened: List<Folder> = emptyList(),
    val folder: Folder? = null,
    val shown: Shown? = null,
    val cover: CoverView? = null,
    /** Goes up when the boxes must show what core has, not what was typed. */
    val fresh: Int = 0,
    val busy: Busy? = null,
    val note: Note? = null,
    val failed: List<FailedFile> = emptyList(),
    val online: Online? = null,
    val link: Link? = null,
    val episodes: Episodes? = null,
    val crop: Cropping? = null,
    val renaming: RenameView? = null,
    val known: Known? = null,
    /** Names looked up online now: how many there were. */
    val checking: Int? = null,
    val settings: Settings? = null,
    val look: Look = Look.System,
    /** Unsaved changes are in the way of something: ask. */
    val asking: Boolean = false,
    /** A newer version of the app. */
    val newVersion: NewVersion? = null,
    val looking: Boolean = false,
    /** What came of a look the user asked for. */
    val looked: String? = null,
)

class Model(application: Application) : AndroidViewModel(application) {
    private val app = application as App
    private val state = MutableStateFlow(Ui())
    val ui: StateFlow<Ui> = state

    /** Quick calls, in the order they were made: typing stays in order. */
    private val quick = Executors.newSingleThreadExecutor().asCoroutineDispatcher()
    private var coverJob: Job? = null
    private var after: (() -> Unit)? = null

    init {
        slow("Starting", then = { lookForUpdate(asked = false) }) {
            app.folders.all().forEach { app.mount(it) }
            val all = it.recover()
            val bad = all.firstOrNull { r -> r.problem != null }
            when {
                bad != null -> say("Saving ${bad.path.fileName()} was cut off, and its old tags couldn't be put back: ${bad.problem}")
                all.isNotEmpty() -> say("Saving ${all[0].path.fileName()} was cut off; its old tags are back.")
            }
        }
    }

    override fun onCleared() {
        app.session.stopCheck()
        player.close()
        quick.close()
    }

    // ── Doing things ─────────────────────────────────────────────────────────

    private fun say(text: String, undo: Boolean = false) = state.update { it.copy(note = Note(text, undo)) }

    /** What core refused. [again] is tried once more when the edits are saved or discarded. */
    private fun refused(e: Trouble, again: () -> Unit) = when (e) {
        is Trouble.Unsaved -> {
            after = again
            state.update { it.copy(asking = true) }
        }
        is Trouble.Say -> say(e.why)
    }

    /**
     * A quick call, then show what changed. [fresh]: typed text may have been
     * replaced; without it the call changes no file, nor which are shown or
     * selected.
     */
    private fun act(fresh: Boolean = true, then: () -> Unit = {}, run: (Session) -> Unit) {
        viewModelScope.launch(quick) {
            try {
                run(app.session)
                look(fresh, files = fresh)
                withContext(Dispatchers.Main) { then() }
            } catch (e: Trouble) {
                refused(e) { act(fresh, then, run) }
            }
        }
    }

    /** One that reads or writes files, with a progress window. */
    private fun slow(label: String, then: () -> Unit = {}, stop: (() -> Unit)? = null, run: (Session) -> Unit) {
        if (state.value.busy != null) return
        state.update { it.copy(busy = Busy(label, null, stop)) }
        viewModelScope.launch {
            val ticking = launch {
                while (true) {
                    delay(200)
                    val at = withContext(Dispatchers.IO) { app.session.working() }
                    state.update { it.copy(busy = Busy(label, at, stop)) }
                }
            }
            val trouble = withContext(Dispatchers.IO) {
                try {
                    run(app.session)
                    null
                } catch (e: Trouble) {
                    e
                }
            }
            ticking.cancel()
            withContext(quick) { look(true) }
            state.update { it.copy(busy = null) }
            if (trouble == null) then() else refused(trouble) { slow(label, then, stop, run) }
        }
    }

    /** One that changes the files: the player lets go of its file meanwhile. */
    private fun writing(label: String, then: () -> Unit = {}, run: (Session) -> Unit) {
        if (state.value.busy != null) return
        val was = player.now.value?.takeIf { it.problem == null }
        val at = player.position()
        player.stop()
        slow(label, run = run, then = {
            // (It may have another name now.)
            val picked = state.value.shown?.files.orEmpty().filter { it.selected }
            val again = was?.let { w -> picked.find { it.path == w.path } ?: picked.singleOrNull() }
            if (again != null) load(again.path, at, was.on)
            then()
        })
    }

    /**
     * Take what is on screen from core; the list only with [files], as it can
     * have thousands and typing shouldn't wait for them.
     */
    private fun look(fresh: Boolean, files: Boolean = true) {
        val s = app.session
        val o = s.overview()
        val shown = if (o.folder == null) null else {
            val any = o.selected > 0u
            Shown(
                overview = o,
                files = state.value.shown?.files?.takeIf { !files } ?: s.files(),
                columns = s.columns(),
                names = s.names(),
                filterFields = s.filterFields(),
                filters = s.filters(),
                form = if (any) s.form() else null,
                titles = if (any) s.titles() else emptyList(),
                tracks = if (any && o.fileType == FileType.VIDEO) s.tracks() else emptyList(),
                hints = if (any) s.suggestions() else emptyList(),
                saveCount = s.saveCount().toInt(),
            )
        }
        state.update {
            it.copy(
                shown = shown,
                type = if (shown != null) o.fileType else it.type,
                fresh = if (fresh) it.fresh + 1 else it.fresh,
            )
        }
        if (fresh) lookAtCover(shown?.form != null)
        // It plays what is being edited, nothing else.
        viewModelScope.launch {
            val p = player.now.value?.path ?: return@launch
            if (state.value.shown?.files.orEmpty().none { it.path == p && it.selected }) player.stop()
        }
    }

    private fun lookAtCover(any: Boolean) {
        coverJob?.cancel()
        coverJob = viewModelScope.launch {
            val c = if (any) withContext(Dispatchers.IO) { app.session.cover() } else null
            state.update { it.copy(cover = c) }
        }
    }

    private fun written(r: Saved) {
        state.update { it.copy(failed = r.failed) }
        say(r.note, undo = r.failed.isEmpty())
        thumbs.clear()
    }

    // ── Pages ────────────────────────────────────────────────────────────────

    private fun go(p: Page) = state.update { it.copy(page = p) }

    fun choose(type: FileType) {
        viewModelScope.launch(quick) {
            val opened = app.opened(type)
            state.update { it.copy(type = type, opened = opened, page = Page.Folders) }
        }
    }

    fun picked(tree: Uri) {
        viewModelScope.launch(Dispatchers.IO) {
            val f = app.folders.add(tree)
            app.mount(f)
            withContext(Dispatchers.Main) { open(f) }
        }
    }

    fun open(f: Folder) {
        val type = state.value.type
        slow("Reading ${f.name}", then = { state.update { it.copy(folder = f, page = Page.Files) } }) { s ->
            thumbs.clear()
            s.open(f.path, type)?.let { say(it) }
        }
    }

    fun forget(f: Folder) {
        val type = state.value.type
        viewModelScope.launch(quick) {
            app.session.forgetFolder(type, f.path)
            val opened = app.opened(type)
            state.update { it.copy(opened = opened) }
        }
    }

    fun edit() = go(Page.Edit)

    fun back() {
        when (state.value.page) {
            Page.Start -> {}
            Page.Folders -> go(Page.Start)
            Page.Files -> leave { choose(state.value.type) }
            Page.Edit -> leave { go(Page.Files) }
        }
    }

    /** From the files when the form is beside them. */
    fun backToStart() = leave { choose(state.value.type) }

    fun noPicker() = say("This device has no app to choose folders with.")

    /** Edits not saved are asked about first. */
    private fun leave(then: () -> Unit) {
        if (state.value.shown?.overview?.unsaved == true) refused(Trouble.Unsaved()) { then() } else then()
    }

    /** Another app may have changed files meanwhile. */
    fun returned() {
        val now = state.value
        if (now.busy != null || now.shown == null || now.page < Page.Files) return
        viewModelScope.launch {
            try {
                withContext(Dispatchers.IO) { app.session.rescan() }?.let { say(it) }
            } catch (e: Trouble) {
                refused(e) {}
            }
            // Typing goes on meanwhile: leave the boxes alone.
            withContext(quick) { look(state.value.shown?.overview?.unsaved != true) }
        }
    }

    fun refresh() = slow("Reading") { s -> thumbs.clear(); s.rescan()?.let { say(it) } }

    // ── Files and names ──────────────────────────────────────────────────────

    fun setType(t: FileType) = act { it.setType(t) }
    fun search(q: String) = act { it.search(q) }
    fun sortBy(field: String) = act { it.sortBy(field) }
    fun toggle(row: Int, range: Boolean) = act { it.toggle(row.toUInt(), range) }
    fun selectOnly(path: String, then: () -> Unit = {}) = act(then = then) { it.selectOnly(path) }
    fun sortByName() = act { it.sortByName() }
    fun setColumns(widths: List<Float>) = act(fresh = false) { it.setColumns(widths) }
    fun selectAll() = act { it.selectAll() }
    fun selectNone() = act { it.selectNone() }
    fun selectSame(t: SameTag) = act { it.selectSame(t.field.key, t.value, false) }
    suspend fun sharedTags(path: String): List<SameTag> = withContext(quick) { app.session.sharedTags(path) }

    fun filterBy(field: String) = act(fresh = false) { it.filterBy(field) }
    fun findName(q: String) = act(fresh = false) { it.findName(q) }
    fun tickName(name: String, range: Boolean = false) = act { it.tickName(name, range) }
    fun tickSimilar() = act { if (!it.tickSimilar()) say("No similar names found.") }
    fun dropFilter(field: String) = act { it.dropFilter(field) }
    fun typeRename(to: String) = act(fresh = false) { it.typeRename(to) }
    fun renameNames() = writing("Saving") { written(it.renameNames()) }

    // ── The form ─────────────────────────────────────────────────────────────

    fun type(field: String, text: String) = act(fresh = false) { it.typeField(field, text) }
    fun clear(field: String) = act { it.clearField(field) }
    fun revert(field: String) = act { it.revertField(field) }
    fun typeTitle(path: String, text: String) = act(fresh = false) { it.typeTitle(path, text) }
    fun typeNumber(path: String, text: String) = act(fresh = false) { it.typeNumber(path, text) }
    fun planEpisodes(titles: EpisodeTitles, tracks: Boolean) {
        viewModelScope.launch(quick) {
            val plan = app.session.planEpisodes(titles, tracks)
            state.update { it.copy(episodes = Episodes(titles, tracks, plan)) }
        }
    }

    fun leaveEpisodes() = state.update { it.copy(episodes = null) }

    fun useEpisodes() {
        val e = state.value.episodes ?: return
        leaveEpisodes()
        act { it.useEpisodes(e.titles, e.tracks) }
    }

    fun numberInOrder() = act { it.numberInOrder() }
    fun typeFileName(text: String) = act(fresh = false) { it.typeFileName(text) }
    fun useFileName(text: String) = act { it.typeFileName(text) }
    fun useText(field: String, text: String) = act { it.typeField(field, text) }
    fun typeTrack(id: ULong, text: String) = act(fresh = false) { it.typeTrack(id, text) }
    fun followTitle(on: Boolean) = act { it.followTitle(on) }
    fun accept(ids: List<UInt>) = act { it.accept(ids) }
    fun keepAsIs(id: UInt) = act { it.keepAsIs(id) }
    suspend fun nameHints(field: String, typed: String): List<String> = withContext(quick) { app.session.nameHints(field, typed) }
    fun completed(field: String, typed: String, name: String, then: (String) -> Unit) {
        viewModelScope.launch { then(withContext(quick) { app.session.takeHint(field, typed, name) }) }
    }
    fun takeHint(field: String, typed: String, name: String) = act { it.typeField(field, it.takeHint(field, typed, name)) }

    fun setCover(picture: Uri) = slow("Reading the picture") {
        val data = try {
            app.contentResolver.openInputStream(picture)?.use { s -> s.readBytes() }
        } catch (_: Exception) {
            null
        }
        it.setCover(data ?: throw Trouble.Say("The picture can't be read."))
    }

    fun removeCover() = act { it.removeCover() }
    fun revertCover() = act { it.revertCover() }
    fun coverForAlbum(on: Boolean) = act(fresh = false) { it.coverForAlbum(on) }

    // ── Covers online ────────────────────────────────────────────────────────

    /** The one thing asked of the internet now; what came before isn't wanted any more. */
    private var asking: Job? = null

    private fun online(change: (Online) -> Online) = state.update { it.copy(online = it.online?.let(change)) }

    /** Something slow for the search page. Its trouble is shown there. */
    private fun ask(run: suspend () -> Unit) {
        stopAsking()
        asking = viewModelScope.launch {
            try {
                run()
            } catch (e: Trouble) {
                online { it.copy(searching = false, picking = null, problem = (e as? Trouble.Say)?.why ?: "That didn't work.") }
            }
        }
    }

    fun openCovers() {
        viewModelScope.launch {
            try {
                val (search, key) = withContext(quick) { app.session.coverSearch() to app.session.options().tmdbKey.isNotEmpty() }
                state.update { it.copy(online = Online(search, key)) }
                if (search.title.isNotBlank()) findCovers(search)
            } catch (e: Trouble) {
                refused(e, ::openCovers)
            }
        }
    }

    fun findCovers(search: CoverSearch) = ask {
        val type = state.value.type
        online { it.copy(ask = search, searching = true, answer = null, problem = null, chosen = null) }
        val link = search.title.startsWith("https://") || search.title.startsWith("http://")
        // (An IMDb link says which film it is.)
        if (link && !(type == FileType.VIDEO && "imdb.com/" in search.title)) {
            withContext(Dispatchers.IO) { app.session.setCoverFromLink(search.title) }
            covered()
        } else {
            val a = withContext(Dispatchers.IO) { app.session.findCovers(search) }
            online { it.copy(searching = false, answer = a, problem = a.problem) }
            if (a.sure) show(a.choices[0])
        }
    }

    fun chooseCover(c: CoverChoice) = ask { show(c) }

    private suspend fun show(c: CoverChoice) {
        online { it.copy(chosen = c, pictures = c.pictures, problem = null, imdb = null) }
        val id = c.imdb.ifEmpty { if (c.imdbAt.isEmpty()) "" else withContext(Dispatchers.IO) { app.session.imdbOf(c.imdbAt) }.orEmpty() }
        if (id.isNotEmpty()) {
            val now = withContext(quick) { app.session.imdbState(id) }
            online { it.copy(chosen = c.copy(imdb = id), imdb = now) }
        }
        val more = c.pictures.firstOrNull { it.more.isNotEmpty() } ?: return
        val others = withContext(Dispatchers.IO) { app.session.morePictures(more) }
        online { it.copy(pictures = (c.pictures + others).distinctBy { p -> p.thumb }) }
    }

    fun keepImdb(id: String) = act { s ->
        s.keepImdb(id)
        val now = s.imdbState(id)
        online { it.copy(imdb = now) }
    }

    fun copy(text: String) {
        app.getSystemService(ClipboardManager::class.java).setPrimaryClip(ClipData.newPlainText("IMDb ID", text))
        // Newer Androids show it themselves.
        if (Build.VERSION.SDK_INT < Build.VERSION_CODES.TIRAMISU) say("Copied.")
    }

    fun usePicture(p: CoverPicture) = ask {
        online { it.copy(picking = p, problem = null) }
        withContext(Dispatchers.IO) { app.session.usePicture(p) }
        covered()
    }

    /** The picture is in the form. */
    private suspend fun covered() {
        state.update { it.copy(online = null, link = null) }
        withContext(quick) { look(true) }
    }

    /** With the link copied last, if it is one. */
    fun openLink() {
        val clip = app.getSystemService(ClipboardManager::class.java).primaryClip
        val copied = clip?.takeIf { it.itemCount > 0 }?.getItemAt(0)?.coerceToText(app)?.toString()?.trim().orEmpty()
        state.update { it.copy(link = Link(if (isLink(copied)) copied else "")) }
    }

    fun typeLink(text: String) = state.update { it.copy(link = it.link?.copy(text = text, problem = null)) }

    fun useLink() {
        val text = state.value.link?.text?.trim() ?: return
        if (!isLink(text)) return state.update { it.copy(link = it.link?.copy(problem = "A link starts with https://")) }
        stopAsking()
        state.update { it.copy(link = it.link?.copy(loading = true, problem = null)) }
        asking = viewModelScope.launch {
            try {
                withContext(Dispatchers.IO) { app.session.setCoverFromLink(text) }
                covered()
            } catch (e: Trouble) {
                state.update { it.copy(link = it.link?.copy(loading = false, problem = (e as? Trouble.Say)?.why ?: "That didn't work.")) }
            }
        }
    }

    fun closeLink() {
        stopAsking()
        state.update { it.copy(link = null) }
    }

    private fun isLink(s: String) = (s.startsWith("https://") || s.startsWith("http://")) && s.none(Char::isWhitespace)

    private fun stopAsking() {
        asking?.cancel()
        app.session.stopLoadingCover()
    }

    fun backFromCovers() {
        stopAsking()
        online { it.copy(searching = false, picking = null, problem = null) }
        state.update { it.copy(online = it.online?.takeIf { o -> o.chosen != null }?.copy(chosen = null)) }
    }

    fun useKey(key: String) {
        viewModelScope.launch {
            withContext(quick) { app.session.setOptions(app.session.options().copy(tmdbKey = key.trim())) }
            online { it.copy(haveKey = key.isNotBlank()) }
            state.value.online?.ask?.takeIf { it.title.isNotBlank() }?.let(::findCovers)
        }
    }

    val onlineThumbs = Thumbs(side = 360, atOnce = 4, keep = 60) { app.session.thumbnail(it) }

    // ── Cropping the cover ───────────────────────────────────────────────────

    fun openCrop() {
        var c: Cropping? = null
        slow("Opening the cover", then = { state.update { it.copy(crop = c) } }) { c = it.cropStart().toCropping() }
    }

    fun closeCrop() = state.update { it.copy(crop = null) }

    private fun cropped(area: CropArea?) = state.update { it.copy(crop = it.crop?.run { copy(area = area ?: this.area) }) }

    fun cropShape(s: CropShape) {
        cropped(app.session.cropShape(s))
        state.update { it.copy(crop = it.crop?.copy(shape = s)) }
    }

    fun cropWhole() {
        cropped(app.session.cropWhole())
        state.update { it.copy(crop = it.crop?.copy(shape = CropShape.FREE)) }
    }

    fun cropDrag(side: Int, end: Int, from: CropArea, dx: Float, dy: Float) = cropped(app.session.cropDrag(side.toByte(), end.toByte(), from, dx, dy))

    fun cropApply() = slow("Cropping", then = ::closeCrop) { it.cropApply() }

    // ── Listening ────────────────────────────────────────────────────────────

    val player = Player(application)

    private fun load(path: String, at: Int, play: Boolean) {
        viewModelScope.launch {
            val file = withContext(Dispatchers.IO) { app.address(path) }
            if (file == null) say("This file can't be played here.") else player.load(path, file, at, play)
        }
    }

    /** Play this file, or pause / go on when it is the loaded one. */
    fun listen(path: String) {
        val p = player.now.value
        if (p?.path == path && p.problem == null) player.toggle() else load(path, 0, true)
    }

    fun playOnly(path: String) = selectOnly(path) { listen(path) }

    fun playOrPause() {
        val files = state.value.shown?.takeIf { it.overview.fileType != FileType.VIDEO }?.files.orEmpty()
        listen(player.now.value?.path ?: files.firstOrNull { it.selected }?.path ?: return)
    }

    // ── Renaming a book's files ──────────────────────────────────────────────

    private fun renaming(run: (Session) -> Unit) {
        viewModelScope.launch(quick) {
            try {
                run(app.session)
                val v = app.session.renameFilesView()
                state.update { it.copy(renaming = v) }
            } catch (e: Trouble) {
                refused(e) { renaming(run) }
            }
        }
    }

    fun openRename() = renaming { it.renameFilesStart() }
    fun renamePattern(p: String) = renaming { it.renameFilesPattern(p) }
    fun renameNumber(row: Int, n: String) = renaming { it.renameFilesNumber(row.toUInt(), n) }
    fun renameSkip(row: Int) = renaming { it.renameFilesSkip(row.toUInt()) }
    fun closeRename() = state.update { it.copy(renaming = null) }
    fun renameFiles() = writing("Renaming", then = ::closeRename) { written(it.renameFiles()) }

    // ── Known names ──────────────────────────────────────────────────────────

    fun openKnown() = knownOf(state.value.type)
    fun closeKnown() = state.update { it.copy(known = null) }

    fun knownOf(type: FileType, field: String? = null) {
        viewModelScope.launch(quick) { lookAtKnown(type, field) }
    }

    private fun lookAtKnown(type: FileType, field: String?) {
        val s = app.session
        val fields = s.knownFields(type)
        val key = field ?: fields.first().key
        val k = Known(type, key, fields, s.knownNames(type, key), s.namesToCheck().toInt(), s.foundSpellings(), if (state.value.shown == null) 0 else s.respellCount().toInt())
        state.update { it.copy(known = k) }
    }

    private fun known(run: (Session, Known) -> Unit) {
        viewModelScope.launch(quick) {
            val k = state.value.known ?: return@launch
            run(app.session, k)
            lookAtKnown(k.type, k.field)
        }
    }

    fun forgetName(name: String) = known { s, k -> s.forgetName(k.type, k.field, name) }
    fun pickSpelling(found: Spelt, use: Boolean) = known { s, _ -> s.pickSpelling(found, use) }
    fun respell() = writing("Saving", then = { known { _, _ -> } }) { written(it.respell()) }
    fun stopCheck() = app.session.stopCheck()

    fun checkNames() {
        if (state.value.checking != null) return
        viewModelScope.launch {
            state.update { it.copy(checking = it.known?.left ?: 0) }
            val watching = launch {
                while (true) {
                    delay(1000)
                    known { _, _ -> }
                }
            }
            try {
                withContext(Dispatchers.IO) { app.session.checkNames() }
            } catch (e: Trouble) {
                refused(e) {}
            }
            watching.cancel()
            state.update { it.copy(checking = null) }
            known { _, _ -> }
        }
    }

    // ── Settings ─────────────────────────────────────────────────────────────

    private val own = app.getSharedPreferences("settings", Application.MODE_PRIVATE)

    init {
        val look = Look.entries.find { it.name == own.getString("look", null) } ?: Look.System
        state.update { it.copy(look = look) }
    }

    fun useLook(l: Look) {
        own.edit { putString("look", l.name) }
        state.update { it.copy(look = l) }
    }

    private fun settings(run: (Session) -> Unit) {
        viewModelScope.launch(quick) {
            run(app.session)
            val s = Settings(app.session.options(), FileType.entries.associateWith { app.opened(it).size })
            state.update { it.copy(settings = s) }
        }
    }

    fun openSettings() = settings {}
    fun setOptions(o: Options) = settings { it.setOptions(o) }

    /** A sign or word separates names, or no longer; [then] gets what is wrong with it. */
    fun setSplit(text: String, on: Boolean, then: (String?) -> Unit = {}) = settings { s ->
        val problem = try {
            s.setSplit(text, on)
            null
        } catch (e: Trouble.Say) {
            e.why
        }
        viewModelScope.launch { then(problem) }
    }
    fun forgetAll(type: FileType) = settings { s -> s.recentFolders(type).forEach { s.forgetFolder(type, it) } }
    fun resetOptions() {
        useLook(Look.System)
        settings { it.resetOptions() }
    }

    fun closeSettings() {
        state.update { it.copy(settings = null) }
        viewModelScope.launch(quick) {
            // What is shown follows them; typing stays.
            look(state.value.shown?.overview?.unsaved != true)
            val opened = app.opened(state.value.type)
            state.update { it.copy(opened = opened) }
        }
    }

    // ── Newer versions ───────────────────────────────────────────────────────

    /** Not where a store brings them. */
    val updatesItself = app.updatesItself()

    fun lookForUpdate(asked: Boolean) {
        if (!updatesItself || state.value.looking) return
        state.update { it.copy(looking = true, looked = null) }
        viewModelScope.launch {
            var said: String? = null
            var found: NewVersion? = null
            try {
                found = withContext(Dispatchers.IO) { app.session.lookForUpdate(asked) }
                said = found?.let { "${it.label} is out." } ?: "You have the newest version."
            } catch (e: Trouble) {
                said = e.message
            }
            state.update { it.copy(looking = false, looked = said.takeIf { asked }, newVersion = found) }
        }
    }

    fun getUpdate() {
        val v = state.value.newVersion ?: return
        var apk = ""
        slow("Downloading Halo Tagsmith ${v.label}", then = { if (!app.install(apk)) say("Can't open Android's installer.") }, stop = app.session::stopUpdate) {
            apk = it.downloadUpdate(app.updateFolder().path)
        }
    }

    fun whatsNew() {
        val v = state.value.newVersion ?: return
        if (!app.openPage(v.page)) say("There is no browser to open ${v.page}")
    }

    fun skipUpdate() {
        state.update { it.copy(newVersion = null, looked = null) }
        viewModelScope.launch(quick) { app.session.skipUpdate() }
    }

    // ── Saving ───────────────────────────────────────────────────────────────

    fun save() = writing("Saving") { written(it.save()) }
    fun undo() = writing("Restoring") { s -> s.undo().let { written(it); say(it.note) } }
    fun discard() = act { it.discard() }
    fun repair(path: String) = writing("Repairing") {
        it.repair(path)
        say("Repaired. The sound is as it was.")
    }

    fun saveAndGo() {
        val next = after
        stay()
        // Not when a file failed: its edits are still there.
        writing("Saving", then = { if (state.value.shown?.overview?.unsaved != true) next?.invoke() }) { written(it.save()) }
    }

    fun discardAndGo() {
        val next = after
        stay()
        act(then = { next?.invoke() }) { it.discard() }
    }

    fun stay() {
        after = null
        state.update { it.copy(asking = false) }
    }

    fun noteSeen() = state.update { it.copy(note = null) }
    fun failedSeen() = state.update { it.copy(failed = emptyList()) }

    // ── Small covers for the list ────────────────────────────────────────────

    /** Few at a time: each is read out of its whole file. */
    val thumbs = Thumbs { app.session.coverOf(it) }
}

fun String.fileName() = substringAfterLast('/')
