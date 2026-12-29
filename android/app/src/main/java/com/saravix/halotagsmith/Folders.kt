package com.saravix.halotagsmith

import android.content.Context
import android.content.Intent
import android.net.Uri
import android.provider.DocumentsContract
import androidx.core.content.edit

/** A folder the user let us into, and the path core knows it by. */
data class Folder(val path: String, val name: String, val place: String, val tree: Uri, val real: String)

/**
 * The folders picked so far. Each keeps its number for good: undo, swaps cut
 * off and the list of folders opened before go by its path.
 */
class Folders(private val context: Context) {
    private val kept = context.getSharedPreferences("folders", Context.MODE_PRIVATE)

    /** Those Android still lets us into. */
    fun all(): List<Folder> {
        val allowed = context.contentResolver.persistedUriPermissions.filter { it.isWritePermission }.map { it.uri }
        return kept.all.mapNotNull { (key, uri) ->
            if (!key.startsWith("/picked/")) return@mapNotNull null
            folder(key, Uri.parse(uri as String)).takeIf { it.tree in allowed }
        }
    }

    /** Remember a folder just picked. */
    fun add(tree: Uri): Folder {
        val both = Intent.FLAG_GRANT_READ_URI_PERMISSION or Intent.FLAG_GRANT_WRITE_URI_PERMISSION
        context.contentResolver.takePersistableUriPermission(tree, both)
        // (Picked again after its permission was taken away: the same number.)
        val old = kept.all.entries.find { it.value == tree.toString() }?.key
        if (old != null) return folder(old, tree)
        val next = kept.getInt("next", 1)
        val path = "/picked/$next"
        kept.edit {
            putInt("next", next + 1)
            putString(path, tree.toString())
        }
        return folder(path, tree)
    }

    private fun folder(path: String, tree: Uri): Folder {
        val id = DocumentsContract.getTreeDocumentId(tree)
        val below = id.substringAfter(':')
        val volume = when {
            tree.authority != "com.android.externalstorage.documents" -> "Another app"
            id.startsWith("primary:") || id.startsWith("home:") -> "Phone storage"
            else -> "SD card or USB"
        }
        val outer = below.trim('/').substringBeforeLast('/', "").replace("/", " / ")
        val place = if (outer.isEmpty()) volume else "$volume / $outer"
        return Folder(path, below.trim('/').substringAfterLast('/').ifEmpty { volume }, place, tree, below.trim('/'))
    }
}
