package com.saravix.halotagsmith

import android.graphics.Bitmap
import android.graphics.BitmapFactory
import android.util.LruCache
import androidx.compose.ui.graphics.ImageBitmap
import androidx.compose.ui.graphics.asImageBitmap
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.sync.Semaphore
import kotlinx.coroutines.sync.withPermit
import kotlinx.coroutines.withContext

/** A picture about [side] pixels large; null when it can't be read. */
fun decode(data: ByteArray, side: Int): Bitmap? {
    val size = BitmapFactory.Options().apply { inJustDecodeBounds = true }
    BitmapFactory.decodeByteArray(data, 0, data.size, size)
    var less = 1
    while (minOf(size.outWidth, size.outHeight) / (less * 2) >= side) less *= 2
    return BitmapFactory.decodeByteArray(data, 0, data.size, BitmapFactory.Options().apply { inSampleSize = less })
}

/** Small pictures for a list, kept while there is room. */
class Thumbs(private val side: Int = 96, atOnce: Int = 2, keep: Int = 400, private val read: (String) -> ByteArray?) {
    private class Slot(val picture: ImageBitmap?)

    private val kept = LruCache<String, Slot>(keep)
    private val turn = Semaphore(atOnce)

    fun now(path: String): ImageBitmap? = kept.get(path)?.picture

    suspend fun load(path: String): ImageBitmap? {
        kept.get(path)?.let { return it.picture }
        return turn.withPermit {
            withContext(Dispatchers.IO) {
                val picture = read(path)?.let { decode(it, side) }?.asImageBitmap()
                kept.put(path, Slot(picture))
                picture
            }
        }
    }

    fun clear() = kept.evictAll()
}
