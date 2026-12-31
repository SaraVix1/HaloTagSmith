package com.saravix.halotagsmith

import android.graphics.Bitmap
import androidx.compose.foundation.Canvas
import androidx.compose.foundation.gestures.detectDragGestures
import androidx.compose.foundation.horizontalScroll
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.BoxWithConstraints
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.heightIn
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.layout.widthIn
import androidx.compose.foundation.rememberScrollState
import androidx.compose.material3.FilterChip
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.runtime.getValue
import androidx.compose.runtime.remember
import androidx.compose.runtime.rememberUpdatedState
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.geometry.Offset
import androidx.compose.ui.geometry.Size
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.graphics.ImageBitmap
import androidx.compose.ui.graphics.asImageBitmap
import androidx.compose.ui.graphics.drawscope.Stroke
import androidx.compose.ui.graphics.drawscope.clipRect
import androidx.compose.ui.input.pointer.pointerInput
import androidx.compose.ui.platform.LocalDensity
import androidx.compose.ui.semantics.contentDescription
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.unit.IntSize
import androidx.compose.ui.unit.dp
import java.nio.ByteBuffer
import kotlin.math.abs
import kotlin.math.roundToInt
import uniffi.tagsmith_ffi.CropArea
import uniffi.tagsmith_ffi.CropShape
import uniffi.tagsmith_ffi.CropStart

data class Cropping(val picture: ImageBitmap, val width: Float, val height: Float, val shapes: List<CropShape>, val shape: CropShape, val area: CropArea)

fun CropStart.toCropping(): Cropping {
    val b = Bitmap.createBitmap(shownWidth.toInt(), shownHeight.toInt(), Bitmap.Config.ARGB_8888)
    b.copyPixelsFromBuffer(ByteBuffer.wrap(shown))
    return Cropping(b.asImageBitmap(), width.toFloat(), height.toFloat(), shapes, shape, area)
}

@Composable
fun CropPage(c: Cropping, model: Model, modifier: Modifier) = Box(modifier, Alignment.TopCenter) {
    Column(Modifier.widthIn(max = 840.dp).fillMaxSize()) {
        Head("Crop the cover", "${c.area.width.roundToInt()} × ${c.area.height.roundToInt()} pixels", model::closeCrop)
        Row(Modifier.horizontalScroll(rememberScrollState()).padding(horizontal = 16.dp), Arrangement.spacedBy(8.dp)) {
            c.shapes.forEach { s ->
                val label = s.name.lowercase().replaceFirstChar(Char::uppercase)
                FilterChip(s == c.shape, { model.cropShape(s) }, { Text(label) }, Modifier.heightIn(min = 48.dp))
            }
        }
        BoxWithConstraints(Modifier.weight(1f).fillMaxWidth().padding(24.dp), Alignment.Center) {
            val scale = minOf(constraints.maxWidth / c.width, constraints.maxHeight / c.height)
            Picture(c, scale, model)
        }
        Text("Drag the box, its sides or corners.", Modifier.align(Alignment.CenterHorizontally), color = quiet)
        Row(Modifier.padding(16.dp), Arrangement.spacedBy(10.dp)) {
            LineBtn("Whole picture", Modifier.heightIn(min = 52.dp), onClick = model::cropWhole)
            MainBtn("Crop", Modifier.weight(1f), Icons.Crop, onClick = model::cropApply)
        }
    }
}

@Composable
private fun Picture(c: Cropping, scale: Float, model: Model) {
    val now by rememberUpdatedState(c.area)
    val line = MaterialTheme.colorScheme.primary
    val (w, h) = with(LocalDensity.current) { (c.width * scale).toDp() to (c.height * scale).toDp() }
    val touch = remember(c.picture, scale) {
        Modifier.pointerInput(Unit) {
            val near = 32.dp.toPx()
            var from: CropArea? = null
            var grip = 0 to 0
            var moved = Offset.Zero
            detectDragGestures(
                onDragStart = { p ->
                    val a = now
                    // The nearer of the two sides, when the finger is by it.
                    fun side(at: Float, start: Float, len: Float): Int? {
                        val (d1, d2) = abs(at - start * scale) to abs(at - (start + len) * scale)
                        return when {
                            minOf(d1, d2) <= near -> if (d1 < d2) -1 else 1
                            at > start * scale && at < (start + len) * scale -> 0
                            else -> null
                        }
                    }
                    val (x, y) = side(p.x, a.x, a.width) to side(p.y, a.y, a.height)
                    from = if (x != null && y != null) a else null
                    grip = (x ?: 0) to (y ?: 0)
                    moved = Offset.Zero
                },
                onDrag = { change, by ->
                    change.consume()
                    moved += by
                    from?.let { model.cropDrag(grip.first, grip.second, it, moved.x / scale, moved.y / scale) }
                },
            )
        }
    }
    Canvas(Modifier.size(w, h).semantics { contentDescription = "The cover, with the part to keep" }.then(touch)) {
        val whole = IntSize(size.width.roundToInt(), size.height.roundToInt())
        drawImage(c.picture, dstSize = whole)
        drawRect(Color.Black.copy(alpha = .6f))
        val at = Offset(c.area.x * scale, c.area.y * scale)
        val part = Size(c.area.width * scale, c.area.height * scale)
        clipRect(at.x, at.y, at.x + part.width, at.y + part.height) { drawImage(c.picture, dstSize = whole) }
        drawRect(line, at, part, style = Stroke(2.dp.toPx()))
        for (x in listOf(0f, .5f, 1f)) for (y in listOf(0f, .5f, 1f)) {
            if (x != .5f || y != .5f) drawCircle(line, 7.dp.toPx(), at + Offset(part.width * x, part.height * y))
        }
    }
}
