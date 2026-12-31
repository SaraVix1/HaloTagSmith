package com.saravix.halotagsmith

import android.Manifest
import android.content.ActivityNotFoundException
import android.content.Context
import android.content.Intent
import android.content.pm.PackageManager
import android.net.Uri
import androidx.compose.foundation.background
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.Spacer
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.widthIn
import androidx.compose.material3.Button
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.Text
import androidx.compose.material3.TextButton
import androidx.compose.runtime.Composable
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.unit.dp
import androidx.core.content.FileProvider
import java.io.File
import uniffi.tagsmith_ffi.NewVersion

/** Whether this build may install its own new versions; see build.gradle.kts. */
fun Context.updatesItself(): Boolean =
    packageManager.getPackageInfo(packageName, PackageManager.GET_PERMISSIONS).requestedPermissions.orEmpty()
        .contains(Manifest.permission.REQUEST_INSTALL_PACKAGES)

/** Named in res/xml/update_folder.xml; core empties it at the next start. */
fun Context.updateFolder() = File(cacheDir, "tagsmith-update")

/**
 * Hand the APK to Android's installer. It asks the user, the first time also
 * whether Tagsmith may install apps, and refuses an APK signed by anyone else.
 */
fun Context.install(apk: String): Boolean {
    val uri = FileProvider.getUriForFile(this, "com.saravix.halotagsmith.update", File(apk))
    return start(Intent(Intent.ACTION_VIEW).setDataAndType(uri, "application/vnd.android.package-archive").addFlags(Intent.FLAG_GRANT_READ_URI_PERMISSION))
}

fun Context.openPage(url: String) = start(Intent(Intent.ACTION_VIEW, Uri.parse(url)))

private fun Context.start(i: Intent) = try {
    startActivity(i.addFlags(Intent.FLAG_ACTIVITY_NEW_TASK))
    true
} catch (_: ActivityNotFoundException) {
    false
}

@Composable
fun UpdateNotice(v: NewVersion, model: Model, modifier: Modifier = Modifier) =
    Column(modifier.widthIn(max = 640.dp).fillMaxWidth().background(MaterialTheme.colorScheme.secondaryContainer, Round).padding(start = 14.dp, end = 10.dp, top = 10.dp, bottom = 4.dp)) {
        val on = MaterialTheme.colorScheme.onSecondaryContainer
        Text("Halo Tagsmith ${v.label} is out", color = on, style = MaterialTheme.typography.titleSmall)
        Row(Modifier.fillMaxWidth(), verticalAlignment = Alignment.CenterVertically) {
            TextButton(model::whatsNew) { Text("What's new") }
            Spacer(Modifier.weight(1f))
            TextButton(model::skipUpdate) { Text("Later") }
            Button(model::getUpdate, Modifier.padding(start = 6.dp)) { Text("Update") }
        }
    }
