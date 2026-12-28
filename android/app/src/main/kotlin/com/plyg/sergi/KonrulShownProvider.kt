package com.plyg.sergi

import android.content.ContentProvider
import android.content.ContentValues
import android.database.Cursor
import android.database.MatrixCursor
import android.net.Uri
import android.os.ParcelFileDescriptor
import java.io.File

/**
 * What Sergi shows now, for an older Konrul's fling (docs/konrul-contract.md §3; a newer one asks [MainActivity]'s
 * receiver): `/shown` lists the items (the selection,
 * else the open photo or video); an item that isn't in MediaStore (a file another app opened here) is served by
 * `/file/<n>`. Guarded by com.plyg.permission.AIRLINK_API (signature): only Konrul reads it.
 */
class KonrulShownProvider : ContentProvider() {
    override fun onCreate() = true

    override fun query(uri: Uri, projection: Array<out String>?, selection: String?, args: Array<out String>?, sort: String?): Cursor? {
        if (uri.pathSegments.firstOrNull() != "shown") return null
        val cursor = MatrixCursor(arrayOf("uri", "mime", "name"))
        val shown = SergiBridge.shown
        uris(shown).forEachIndexed { n, itemUri -> cursor.addRow(arrayOf(itemUri, shown[n].mime, shown[n].name)) }
        return cursor
    }

    override fun openFile(uri: Uri, mode: String): ParcelFileDescriptor? {
        val segments = uri.pathSegments
        if (segments.size != 2 || segments[0] != "file" || mode != "r") return null
        val item = SergiBridge.shown.getOrNull(segments[1].toIntOrNull() ?: return null) ?: return null
        val path = item.path ?: return null
        return ParcelFileDescriptor.open(File(path), ParcelFileDescriptor.MODE_READ_ONLY)
    }

    override fun getType(uri: Uri): String? =
        uri.pathSegments.getOrNull(1)?.toIntOrNull()?.let { SergiBridge.shown.getOrNull(it)?.mime }

    override fun insert(uri: Uri, values: ContentValues?): Uri? = null
    override fun delete(uri: Uri, selection: String?, args: Array<out String>?) = 0
    override fun update(uri: Uri, values: ContentValues?, selection: String?, args: Array<out String>?) = 0

    companion object {
        const val AUTHORITY = "com.plyg.sergi.airlink"

        /** The items' uris Konrul reads: a MediaStore uri, else this provider's `/file/<n>`. */
        fun uris(shown: List<SergiBridge.Shown>): ArrayList<String> =
            shown.mapIndexedTo(ArrayList()) { n, item -> item.mediaUri?.toString() ?: "content://$AUTHORITY/file/$n" }
    }
}
