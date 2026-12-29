package com.saravix.halotagsmith

import android.content.Context
import android.net.Uri
import android.os.StatFs
import android.os.storage.StorageManager
import android.provider.DocumentsContract
import android.provider.DocumentsContract.Document
import java.util.UUID
import java.util.concurrent.ConcurrentHashMap
import uniffi.tagsmith_ffi.AccessException
import uniffi.tagsmith_ffi.FileInfo
import uniffi.tagsmith_ffi.FolderAccess
import uniffi.tagsmith_ffi.FolderItem
import uniffi.tagsmith_ffi.NewFile

/**
 * A folder the user picked, for core: paths below [under] stand for the
 * documents in [tree]. See `Storage` in tagsmith-core for what each call has
 * to do. Used from several threads at once.
 */
class PickedFolder(private val context: Context, private val under: String, private val tree: Uri) : FolderAccess {
    private val files get() = context.contentResolver

    /** Paths seen so far and their documents. A path not in here is looked up. */
    private val ids = ConcurrentHashMap<String, String>()

    private data class Doc(val id: String, val name: String, val isFolder: Boolean, val info: FileInfo)

    private fun uri(id: String): Uri = DocumentsContract.buildDocumentUriUsingTree(tree, id)

    /** For Android's own player. */
    fun address(path: String): Uri = uri(id(path))

    private fun parent(path: String) = path.substringBeforeLast('/')

    private fun name(path: String) = path.substringAfterLast('/')

    /** What Android throws, as core's errors. "Not found" is only said when a listing shows it. */
    private fun <T> guarded(run: () -> T): T = try {
        run()
    } catch (e: AccessException) {
        throw e
    } catch (_: SecurityException) {
        throw AccessException.Other("Android doesn't let Tagsmith into this folder any more. Choose it again.")
    } catch (e: Exception) {
        throw AccessException.Other(e.message ?: "Android couldn't do it (${e.javaClass.simpleName})")
    }

    private fun query(of: Uri): List<Doc> {
        val cursor = files.query(of, COLUMNS, null, null, null)
            ?: throw AccessException.Other("Android didn't answer")
        return cursor.use { c ->
            buildList {
                while (c.moveToNext()) {
                    val flags = c.getInt(5)
                    val info = FileInfo(
                        size = c.getLong(3).coerceAtLeast(0).toULong(),
                        modified = if (c.isNull(4)) null else c.getLong(4),
                        readOnly = flags and Document.FLAG_SUPPORTS_WRITE == 0,
                    )
                    add(Doc(c.getString(0), c.getString(1) ?: "", c.getString(2) == Document.MIME_TYPE_DIR, info))
                }
            }
        }
    }

    private fun children(folder: String): List<Doc> {
        val all = query(DocumentsContract.buildChildDocumentsUriUsingTree(tree, id(folder)))
        all.forEach { ids["$folder/${it.name}"] = it.id }
        return all
    }

    private fun id(path: String): String {
        if (path == under) return DocumentsContract.getTreeDocumentId(tree)
        return ids[path] ?: look(path).id
    }

    /** In its folder's listing, which is the truth. */
    private fun look(path: String): Doc {
        if (!path.startsWith("$under/")) throw AccessException.NotFound()
        ids.remove(path)
        return children(parent(path)).find { it.name == name(path) } ?: throw AccessException.NotFound()
    }

    /** [run] with the document of [path]; looked up anew if that one is gone. */
    private fun <T> with(path: String, run: (Uri) -> T): T {
        val known = ids[path]
        if (known != null) {
            try {
                return run(uri(known))
            } catch (e: SecurityException) {
                throw e
            } catch (_: Exception) {
                // Renamed or replaced by another app, perhaps.
            }
        }
        return run(uri(look(path).id))
    }

    override fun list(folder: String): List<FolderItem> = guarded {
        children(folder).map { FolderItem(it.name, it.isFolder, if (it.isFolder) null else it.info) }
    }

    override fun info(path: String): FileInfo = guarded {
        with(path) { query(it).single().info }
    }

    override fun open(path: String, write: Boolean): Int = guarded {
        with(path) { u ->
            val f = files.openFileDescriptor(u, if (write) "rw" else "r") ?: throw AccessException.Other("Android didn't open it")
            f.detachFd()
        }
    }

    override fun create(folder: String, prefix: String): NewFile = guarded {
        // This type adds no extension of its own.
        val wanted = prefix + UUID.randomUUID().toString().take(8)
        val made = DocumentsContract.createDocument(files, uri(id(folder)), "application/octet-stream", wanted)
            ?: throw AccessException.Other("Android couldn't make a file there")
        val name = query(made).single().name
        ids["$folder/$name"] = DocumentsContract.getDocumentId(made)
        NewFile(name, open("$folder/$name", true))
    }

    override fun swapIn(new: String, old: String) {
        remove(old)
        rename(new, old)
    }

    override fun rename(from: String, to: String): Unit = guarded {
        if (parent(from) != parent(to)) throw AccessException.Other("It can't be moved to another folder")
        // Android would add " (1)" to a name that is taken.
        if (children(parent(to)).any { it.name == name(to) }) throw AccessException.Other("There is a file named ${name(to)} already")
        val before = uri(id(from))
        val after = DocumentsContract.renameDocument(files, before, name(to)) ?: before
        ids.remove(from)
        val got = query(after).single().name
        ids["${parent(to)}/$got"] = DocumentsContract.getDocumentId(after)
        if (got != name(to)) {
            DocumentsContract.renameDocument(files, after, name(from))
            ids.remove("${parent(to)}/$got")
            throw AccessException.Other("Android doesn't take the name ${name(to)}")
        }
    }

    override fun remove(path: String): Unit = guarded {
        with(path) { if (!DocumentsContract.deleteDocument(files, it)) throw AccessException.Other("Android didn't delete it") }
        ids.remove(path)
    }

    override fun freeSpace(folder: String): ULong = guarded {
        // "primary:Music" or "1A2B-3C4D:Music"; other apps' folders can't tell.
        val volume = id(folder).substringBefore(':', "")
        if (tree.authority != "com.android.externalstorage.documents") throw AccessException.Unsupported()
        val all = context.getSystemService(StorageManager::class.java).storageVolumes
        val found = all.find { if (volume == "primary") it.isPrimary else it.uuid.equals(volume, ignoreCase = true) }
        StatFs((found?.directory ?: throw AccessException.Unsupported()).path).availableBytes.toULong()
    }

    private companion object {
        val COLUMNS = arrayOf(
            Document.COLUMN_DOCUMENT_ID,
            Document.COLUMN_DISPLAY_NAME,
            Document.COLUMN_MIME_TYPE,
            Document.COLUMN_SIZE,
            Document.COLUMN_LAST_MODIFIED,
            Document.COLUMN_FLAGS,
        )
    }
}
