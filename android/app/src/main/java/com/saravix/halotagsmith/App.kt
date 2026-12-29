package com.saravix.halotagsmith

import android.app.Application
import android.net.Uri
import java.util.concurrent.ConcurrentHashMap
import uniffi.tagsmith_ffi.AppFolders
import uniffi.tagsmith_ffi.FileType
import uniffi.tagsmith_ffi.Session
import uniffi.tagsmith_ffi.prepare

class App : Application() {
    val folders by lazy { Folders(this) }

    /** Core. One for the app: it holds the open folder. */
    val session: Session by lazy {
        val own = AppFolders(files = filesDir.path, cache = cacheDir.path)
        prepare(own)
        Session(own)
    }

    private val mounted = ConcurrentHashMap<String, PickedFolder>()

    fun mount(f: Folder) {
        val p = PickedFolder(this, f.path, f.tree)
        mounted[f.path] = p
        session.mount(f.path, p)
        session.callFolder(f.path, f.real)
    }

    /** Where Android finds this file. Slow. */
    fun address(path: String): Uri? = try {
        mounted.entries.find { path.startsWith(it.key + "/") }?.value?.address(path)
    } catch (_: Exception) {
        null
    }

    /** Folders of this type opened before, newest first. */
    fun opened(type: FileType): List<Folder> {
        val all = folders.all().associateBy { it.path }
        return session.recentFolders(type).mapNotNull { all[it] }
    }
}
