package com.saravix.halotagsmith

import androidx.compose.ui.graphics.Color
import androidx.compose.ui.graphics.SolidColor
import androidx.compose.ui.graphics.StrokeCap
import androidx.compose.ui.graphics.StrokeJoin
import androidx.compose.ui.graphics.vector.ImageVector
import androidx.compose.ui.graphics.vector.addPathNodes
import androidx.compose.ui.unit.dp

/** Drawn with lines two wide, like the desktop's. */
private fun lines(name: String, path: String): Lazy<ImageVector> = lazy {
    ImageVector.Builder(name, 24.dp, 24.dp, 24f, 24f).addPath(
        pathData = addPathNodes(path),
        stroke = SolidColor(Color.Black),
        strokeLineWidth = 2f,
        strokeLineCap = StrokeCap.Round,
        strokeLineJoin = StrokeJoin.Round,
    ).build()
}

object Icons {
    val Back by lines("Back", "M19 12H5M12 19l-7-7 7-7")
    val Search by lines("Search", "M21 21l-4.3-4.3M11 19a8 8 0 1 0 0-16 8 8 0 0 0 0 16")
    val Music by lines("Music", "M9 18V5l12-2v13M9 18a3 3 0 1 1-6 0 3 3 0 0 1 6 0M21 16a3 3 0 1 1-6 0 3 3 0 0 1 6 0")
    val Book by lines("Book", "M12 7v14M3 5h6a3 3 0 0 1 3 3 3 3 0 0 1 3-3h6v14h-6a3 3 0 0 0-3 2 3 3 0 0 0-3-2H3z")
    val Film by lines("Film", "M3 4h18v16H3zM8 4v16M16 4v16M3 12h18M3 8h5M3 16h5M16 8h5M16 16h5")
    val Folder by lines("Folder", "M3 6h6l2 3h10v11H3z")
    val Dots by lines("Dots", "M12 5v.01M12 12v.01M12 19v.01")
    val Check by lines("Check", "M5 12l5 5 9-10")
    val Cross by lines("Cross", "M6 6l12 12M18 6L6 18")
    val Down by lines("Down", "M6 9l6 6 6-6")
    val Undo by lines("Undo", "M9 14l-5-5 5-5M4 9h10a6 6 0 0 1 0 12h-3")
    val Image by lines("Image", "M3 4h18v16H3zM3 16l5-5 5 5 3-3 5 5")
    val Bulb by lines("Bulb", "M9 18h6M10 21h4M8 14a6 6 0 1 1 8 0l-1 2H9z")
    val Refresh by lines("Refresh", "M20 11a8 8 0 1 0-2 6M20 5v6h-6")
    val Titles by lines("Titles", "M4 6h16M4 12h10M4 18h7")
    val Play by lines("Play", "M7 4l13 8-13 8z")
    val Pause by lines("Pause", "M8 5v14M16 5v14")
    val Link by lines("Link", "M10 14a4 4 0 0 0 6 0l3-3a4 4 0 0 0-6-6l-1 1M14 10a4 4 0 0 0-6 0l-3 3a4 4 0 0 0 6 6l1-1")
    val Trash by lines("Trash", "M4 7h16M9 7V4h6v3M6 7l1 13h10l1-13M10 11v5M14 11v5")
    val Copy by lines("Copy", "M9 9h11v11H9zM5 15H4V4h11v1")
    val File by lines("File", "M6 3h8l4 4v14H6zM14 3v4h4")
    val Letter by lines("Letter", "M5 7V4h14v3M12 4v16M9 20h6")
    val Similar by lines("Similar", "M4 9c3-4 5-4 8-1s5 3 8-1M4 16c3-4 5-4 8-1s5 3 8-1")
    val Crop by lines("Crop", "M6 2v16h16M2 6h16v16")
    val Person by lines("Person", "M12 12a4 4 0 1 0 0-8 4 4 0 0 0 0 8M4 21a8 8 0 0 1 16 0")
    val Sliders by lines("Sliders", "M4 7h10M18 7h2M14 7a2 2 0 1 0 4 0 2 2 0 0 0-4 0M4 17h2M10 17h10M6 17a2 2 0 1 0 4 0 2 2 0 0 0-4 0")
    val Filter by lines("Filter", "M3 5h18l-7 8v6l-4 2v-8z")
}
