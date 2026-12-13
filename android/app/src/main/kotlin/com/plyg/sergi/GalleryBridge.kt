package com.plyg.sergi

import android.Manifest
import android.app.Activity
import android.content.ContentUris
import android.content.pm.PackageManager
import android.database.ContentObserver
import android.graphics.Bitmap
import android.net.Uri
import android.os.Bundle
import android.os.Handler
import android.os.Looper
import android.provider.MediaStore
import android.util.Size
import java.io.File

/**
 * What the Rust side (app/src/android/) calls for Android's media: the library's rows, the permission, thumbnails.
 * Text crosses as UTF-8 byte arrays (KompozR's way). The natives are `Java_com_plyg_sergi_GalleryBridge_*`
 * exports of libgallery.so.
 */
object GalleryBridge {
    private lateinit var activity: Activity
    private var observer: ContentObserver? = null
    private var lastPermission = -1

    fun init(activity: Activity) {
        this.activity = activity
        nativeInit(this)
        observer?.let { activity.contentResolver.unregisterContentObserver(it) }
        val handler = Handler(Looper.getMainLooper())
        val o = object : ContentObserver(handler) {
            override fun onChange(selfChange: Boolean, uri: Uri?) {
                nativeMediaChanged()
            }
        }
        // The whole media tree: the camera's new photo is announced under images/ (not under file/).
        activity.contentResolver.registerContentObserver(Uri.parse("content://media"), true, o)
        observer = o
        lastPermission = permissionState()
    }

    /** Back in front: read the library again (what changed while away, a permission changed in the settings). */
    fun resumed() {
        if (!::activity.isInitialized) return
        askLocationOnce()
        lastPermission = permissionState()
        nativeMediaChanged()
    }

    fun permissionsResult() {
        lastPermission = permissionState()
        nativeMediaChanged()
    }

    fun activityResult(requestCode: Int, resultCode: Int, data: android.content.Intent?) {
        var ok = resultCode == Activity.RESULT_OK
        if (requestCode == 104) ok = finishOverwrite(ok)
        if (requestCode == 105 && ok) data?.getStringExtra("com.plyg.airlink.extra.TRANSFER_ID")?.let { watchTransfer(it) }
        nativeRequestResult(requestCode, ok)
    }

    // ---- a send's progress (AirLink's /transfers/<id>, contract §3a) ----

    private var transferObserver: ContentObserver? = null

    private fun watchTransfer(id: String) {
        transferObserver?.let { activity.contentResolver.unregisterContentObserver(it) }
        val uri = Uri.parse("content://com.plyg.airlink.api/transfers/$id")
        val o = object : ContentObserver(Handler(Looper.getMainLooper())) {
            override fun onChange(selfChange: Boolean) = nativeTransferChanged(id.toByteArray())
        }
        try {
            activity.contentResolver.registerContentObserver(uri, false, o)
            transferObserver = o
        } catch (e: Exception) { return }
        nativeTransferChanged(id.toByteArray())
    }

    /** The transfer's row (gallery-index's airlink.rs reads it); empty if there is none. */
    fun airlinkTransfer(id: ByteArray): ByteArray = try {
        activity.contentResolver.query(Uri.parse("content://com.plyg.airlink.api/transfers/${String(id)}"), null, null, null, null)?.use { c ->
            if (!c.moveToFirst()) return ByteArray(0)
            val text = { n: String -> c.getColumnIndex(n).let { if (it < 0 || c.isNull(it)) "" else clean(c.getString(it)) } }
            listOf("id", "name", "files_done", "files_total", "bytes_done", "bytes_total", "state", "error")
                .joinToString("\t") { text(it) }.toByteArray()
        } ?: ByteArray(0)
    } catch (e: Exception) { ByteArray(0) }

    /** Cancels a send (contract §3a, optional on AirLink's side). */
    fun cancelTransfer(id: ByteArray) {
        val intent = android.content.Intent("com.plyg.airlink.action.CANCEL_TRANSFER").setPackage("com.plyg.airlink")
            .putExtra("com.plyg.airlink.extra.TRANSFER_ID", String(id))
        activity.runOnUiThread { try { activity.startActivity(intent) } catch (e: Exception) { } }
    }

    // ---- permission: 0 none, 1 the user's selected photos only, 2 all ----

    fun permissionState(): Int {
        val granted = { p: String -> activity.checkSelfPermission(p) == PackageManager.PERMISSION_GRANTED }
        if (android.os.Build.VERSION.SDK_INT >= 33) {
            if (granted(Manifest.permission.READ_MEDIA_IMAGES) && granted(Manifest.permission.READ_MEDIA_VIDEO)) return 2
            if (android.os.Build.VERSION.SDK_INT >= 34 && granted(Manifest.permission.READ_MEDIA_VISUAL_USER_SELECTED)) return 1
            return 0
        }
        return if (granted(Manifest.permission.READ_EXTERNAL_STORAGE)) 2 else 0
    }

    /** Photos' places need ACCESS_MEDIA_LOCATION: asked for once if the media access was given without it. */
    private fun askLocationOnce() {
        if (permissionState() != 2) return
        if (activity.checkSelfPermission(Manifest.permission.ACCESS_MEDIA_LOCATION) == PackageManager.PERMISSION_GRANTED) return
        val prefs = activity.getSharedPreferences("gallery", android.content.Context.MODE_PRIVATE)
        if (prefs.getBoolean("asked_location", false)) return
        prefs.edit().putBoolean("asked_location", true).apply()
        activity.runOnUiThread {
            opensSystemScreen(true)
            activity.requestPermissions(arrayOf(Manifest.permission.ACCESS_MEDIA_LOCATION), 2)
        }
    }

    /** A video's place as its container says it ("+41.0123+028.9876/"): "lat,lon", or empty. */
    fun videoLocation(path: ByteArray): ByteArray {
        val r = android.media.MediaMetadataRetriever()
        return try {
            r.setDataSource(String(path))
            val loc = r.extractMetadata(android.media.MediaMetadataRetriever.METADATA_KEY_LOCATION) ?: return ByteArray(0)
            val m = Regex("([+-]\\d+(?:\\.\\d+)?)([+-]\\d+(?:\\.\\d+)?)").find(loc) ?: return ByteArray(0)
            "${m.groupValues[1]},${m.groupValues[2]}".toByteArray()
        } catch (e: Exception) {
            ByteArray(0)
        } finally {
            r.release()
        }
    }

    /** Whether photos' places can be read. */
    fun hasLocation(): Boolean =
        activity.checkSelfPermission(Manifest.permission.ACCESS_MEDIA_LOCATION) == PackageManager.PERMISSION_GRANTED

    /** A country's name in the phone's language ("TR" → "Türkiye"). */
    fun countryName(code: ByteArray): ByteArray =
        java.util.Locale("", String(code)).getDisplayCountry(java.util.Locale.getDefault()).toByteArray()

    fun requestPermission() {
        val prefs = activity.getSharedPreferences("gallery", android.content.Context.MODE_PRIVATE)
        val main = if (android.os.Build.VERSION.SDK_INT >= 33) Manifest.permission.READ_MEDIA_IMAGES
            else Manifest.permission.READ_EXTERNAL_STORAGE
        // Asked before and Android no longer shows its dialog (denied twice): the app's settings page.
        if (prefs.getBoolean("asked", false) && !activity.shouldShowRequestPermissionRationale(main) && permissionState() == 0) {
            val settings = android.content.Intent(android.provider.Settings.ACTION_APPLICATION_DETAILS_SETTINGS,
                Uri.fromParts("package", activity.packageName, null))
            activity.runOnUiThread { activity.startActivity(settings) }
            return
        }
        prefs.edit().putBoolean("asked", true).apply()
        val wanted = when {
            android.os.Build.VERSION.SDK_INT >= 34 -> arrayOf(Manifest.permission.READ_MEDIA_IMAGES,
                Manifest.permission.READ_MEDIA_VIDEO, Manifest.permission.READ_MEDIA_VISUAL_USER_SELECTED,
                Manifest.permission.ACCESS_MEDIA_LOCATION)
            android.os.Build.VERSION.SDK_INT >= 33 -> arrayOf(Manifest.permission.READ_MEDIA_IMAGES,
                Manifest.permission.READ_MEDIA_VIDEO, Manifest.permission.ACCESS_MEDIA_LOCATION)
            else -> arrayOf(Manifest.permission.READ_EXTERNAL_STORAGE, Manifest.permission.ACCESS_MEDIA_LOCATION)
        }
        activity.runOnUiThread {
            opensSystemScreen(true)
            activity.requestPermissions(wanted, 1)
        }
    }

    // ---- the library ----

    private fun clean(s: String?): String = (s ?: "").replace('\t', ' ').replace('\n', ' ').replace('\r', ' ')

    /** Every image and video, one row each (gallery-index's rows.rs reads them). */
    fun queryMedia(includeTrashed: Boolean): ByteArray {
        val projection = arrayOf(
            MediaStore.Files.FileColumns._ID, MediaStore.Files.FileColumns.DATA, MediaStore.Files.FileColumns.MIME_TYPE,
            MediaStore.Files.FileColumns.MEDIA_TYPE, MediaStore.Files.FileColumns.DATE_TAKEN,
            MediaStore.Files.FileColumns.DATE_MODIFIED, MediaStore.Files.FileColumns.WIDTH,
            MediaStore.Files.FileColumns.HEIGHT, MediaStore.Files.FileColumns.SIZE, MediaStore.Files.FileColumns.DURATION,
            MediaStore.Files.FileColumns.BUCKET_ID, MediaStore.Files.FileColumns.BUCKET_DISPLAY_NAME,
            MediaStore.Files.FileColumns.IS_FAVORITE, MediaStore.Files.FileColumns.IS_TRASHED,
            MediaStore.Files.FileColumns.DATE_EXPIRES,
        )
        val args = Bundle().apply {
            putString(android.content.ContentResolver.QUERY_ARG_SQL_SELECTION,
                "${MediaStore.Files.FileColumns.MEDIA_TYPE} IN (?, ?)")
            putStringArray(android.content.ContentResolver.QUERY_ARG_SQL_SELECTION_ARGS, arrayOf(
                MediaStore.Files.FileColumns.MEDIA_TYPE_IMAGE.toString(), MediaStore.Files.FileColumns.MEDIA_TYPE_VIDEO.toString()))
            if (includeTrashed) putInt(MediaStore.QUERY_ARG_MATCH_TRASHED, MediaStore.MATCH_INCLUDE)
        }
        val out = StringBuilder()
        try {
            activity.contentResolver.query(MediaStore.Files.getContentUri("external"), projection, args, null)?.use { cur ->
                while (cur.moveToNext()) {
                    val video = cur.getInt(3) == MediaStore.Files.FileColumns.MEDIA_TYPE_VIDEO
                    out.append(cur.getLong(0)).append('\t')
                        .append(clean(cur.getString(1))).append('\t')
                        .append(clean(cur.getString(2))).append('\t')
                        .append(if (video) 'V' else 'I').append('\t')
                        .append(cur.getLong(4)).append('\t')
                        .append(cur.getLong(5) * 1000).append('\t')
                        .append(cur.getInt(6)).append('\t')
                        .append(cur.getInt(7)).append('\t')
                        .append(cur.getLong(8)).append('\t')
                        .append(cur.getLong(9)).append('\t')
                        .append(cur.getLong(10)).append('\t')
                        .append(clean(cur.getString(11))).append('\t')
                        .append(cur.getInt(12)).append('\t')
                        .append(cur.getInt(13)).append('\t')
                        .append(cur.getLong(14) * 1000).append('\n')
                }
            }
        } catch (e: SecurityException) {
            // No permission: no rows.
        }
        return out.toString().toByteArray()
    }

    fun contentUri(id: Long, isVideo: Boolean): Uri = ContentUris.withAppendedId(
        if (isVideo) MediaStore.Video.Media.EXTERNAL_CONTENT_URI else MediaStore.Images.Media.EXTERNAL_CONTENT_URI, id)

    /** The item's thumbnail (the system's, `size` pixels on its longer side) written as a JPEG to `outPath`. */
    fun thumbnail(id: Long, isVideo: Boolean, size: Int, outPath: ByteArray): Boolean = try {
        val bitmap = activity.contentResolver.loadThumbnail(contentUri(id, isVideo), Size(size, size), null)
        val target = File(String(outPath))
        val partial = File(target.path + ".part")
        partial.outputStream().use { bitmap.compress(Bitmap.CompressFormat.JPEG, 85, it) }
        bitmap.recycle()
        partial.renameTo(target)
    } catch (e: Exception) {
        false
    }

    // ---- actions on a selection: rows "id\tI|V\n" (UTF-8) ----

    private fun uris(rows: ByteArray): List<Uri> = String(rows).lineSequence().filter { it.isNotBlank() }.mapNotNull {
        val f = it.split('\t')
        f.getOrNull(0)?.toLongOrNull()?.let { id -> contentUri(id, f.getOrNull(1) == "V") }
    }.toList()

    fun share(rows: ByteArray) {
        val list = uris(rows)
        if (list.isEmpty()) return
        val intent = if (list.size == 1) {
            android.content.Intent(android.content.Intent.ACTION_SEND).putExtra(android.content.Intent.EXTRA_STREAM, list[0])
        } else {
            android.content.Intent(android.content.Intent.ACTION_SEND_MULTIPLE)
                .putParcelableArrayListExtra(android.content.Intent.EXTRA_STREAM, ArrayList(list))
        }
        intent.type = activity.contentResolver.getType(list[0]) ?: "*/*"
        if (list.size > 1) intent.type = "*/*"
        intent.addFlags(android.content.Intent.FLAG_GRANT_READ_URI_PERMISSION)
        activity.runOnUiThread { activity.startActivity(android.content.Intent.createChooser(intent, null)) }
    }

    /** The system's confirmation for a change to others' files; its answer comes back through nativeRequestResult. */
    private fun confirm(request: android.app.PendingIntent, code: Int) {
        activity.runOnUiThread {
            try {
                @Suppress("DEPRECATION")
                activity.startIntentSenderForResult(request.intentSender, code, null, 0, 0, 0)
            } catch (e: Exception) {
                nativeRequestResult(code, false)
            }
        }
    }

    fun setFavorite(rows: ByteArray, favorite: Boolean) {
        val list = uris(rows)
        if (list.isNotEmpty()) confirm(MediaStore.createFavoriteRequest(activity.contentResolver, list, favorite), 101)
    }

    fun trash(rows: ByteArray, toTrash: Boolean) {
        val list = uris(rows)
        if (list.isNotEmpty()) confirm(MediaStore.createTrashRequest(activity.contentResolver, list, toTrash), 102)
    }

    fun deleteForever(rows: ByteArray) {
        val list = uris(rows)
        if (list.isNotEmpty()) confirm(MediaStore.createDeleteRequest(activity.contentResolver, list), 103)
    }

    // ---- saving an edit ----

    /**
     * An edited photo (a JPEG at `tempPath`) saved as a new photo beside the original (same folder, its shot time),
     * named `name`. Returns the new item's id, or -1.
     */
    fun saveCopy(srcId: Long, tempPath: ByteArray, name: ByteArray): Long {
        val resolver = activity.contentResolver
        var folder = "Pictures/Sergi/"
        var taken = System.currentTimeMillis()
        resolver.query(contentUri(srcId, false), arrayOf(MediaStore.MediaColumns.RELATIVE_PATH, MediaStore.MediaColumns.DATE_TAKEN),
            null, null, null)?.use { if (it.moveToFirst()) {
                it.getString(0)?.let { p -> folder = p }
                if (!it.isNull(1)) taken = it.getLong(1)
            } }
        val fileName = String(name)
        val values = android.content.ContentValues().apply {
            put(MediaStore.MediaColumns.DISPLAY_NAME, fileName)
            // (a cut-out is a PNG: said as one, or MediaStore would call it .jpg)
            put(MediaStore.MediaColumns.MIME_TYPE, if (fileName.endsWith(".png", true)) "image/png" else "image/jpeg")
            put(MediaStore.MediaColumns.DATE_TAKEN, taken)
            put(MediaStore.MediaColumns.IS_PENDING, 1)
        }
        val uri = insertBeside(folder, false, values) ?: return -1
        return try {
            resolver.openOutputStream(uri, "w")!!.use { out -> File(String(tempPath)).inputStream().use { it.copyTo(out) } }
            resolver.update(uri, android.content.ContentValues().apply { put(MediaStore.MediaColumns.IS_PENDING, 0) }, null, null)
            ContentUris.parseId(uri)
        } catch (e: Exception) {
            resolver.delete(uri, null, null)
            -1
        }
    }

    /**
     * A video's edited copy (Plan 7): its samples from `startUs` (from the key frame before it) to `endUs` copied
     * without re-encoding into a new MP4, turned `rotation` degrees more (the container's orientation), its sound left
     * out if `mute`; put next to the original. Its id, or -1 (a format MediaMuxer can't write, a failure).
     * On the caller's thread (a worker of the Rust side).
     */
    fun editVideo(srcId: Long, startUs: Long, endUs: Long, rotation: Int, mute: Boolean, name: ByteArray): Long {
        val resolver = activity.contentResolver
        val src = contentUri(srcId, true)
        val tmp = File(activity.cacheDir, "edited-video.mp4").apply { delete() }
        val extractor = android.media.MediaExtractor()
        var muxer: android.media.MediaMuxer? = null
        try {
            resolver.openFileDescriptor(src, "r")!!.use { extractor.setDataSource(it.fileDescriptor) }
            val retriever = android.media.MediaMetadataRetriever()
            val baseRotation = try {
                retriever.setDataSource(activity, src)
                retriever.extractMetadata(android.media.MediaMetadataRetriever.METADATA_KEY_VIDEO_ROTATION)?.toIntOrNull() ?: 0
            } catch (e: Exception) { 0 } finally { retriever.release() }
            val m = android.media.MediaMuxer(tmp.path, android.media.MediaMuxer.OutputFormat.MUXER_OUTPUT_MPEG_4)
            muxer = m
            m.setOrientationHint(((baseRotation + rotation) % 360 + 360) % 360)
            val tracks = HashMap<Int, Int>()
            var maxSize = 1 shl 20
            for (i in 0 until extractor.trackCount) {
                val f = extractor.getTrackFormat(i)
                val mime = f.getString(android.media.MediaFormat.KEY_MIME) ?: continue
                val audio = mime.startsWith("audio/")
                if (!audio && !mime.startsWith("video/")) continue
                if (audio && mute) continue
                extractor.selectTrack(i)
                tracks[i] = m.addTrack(f)
                if (f.containsKey(android.media.MediaFormat.KEY_MAX_INPUT_SIZE)) {
                    maxSize = maxOf(maxSize, f.getInteger(android.media.MediaFormat.KEY_MAX_INPUT_SIZE))
                }
            }
            if (tracks.isEmpty()) return -1
            extractor.seekTo(startUs, android.media.MediaExtractor.SEEK_TO_PREVIOUS_SYNC)
            val buffer = java.nio.ByteBuffer.allocate(maxSize)
            val info = android.media.MediaCodec.BufferInfo()
            val done = HashSet<Int>()
            var first = -1L
            m.start()
            while (done.size < tracks.size) {
                val track = extractor.sampleTrackIndex
                if (track < 0) break
                val size = extractor.readSampleData(buffer, 0)
                if (size < 0) break
                val t = extractor.sampleTime
                if (t > endUs) {
                    done.add(track)
                } else {
                    if (first < 0) first = t
                    info.set(0, size, maxOf(0L, t - first),
                        if (extractor.sampleFlags and android.media.MediaExtractor.SAMPLE_FLAG_SYNC != 0)
                            android.media.MediaCodec.BUFFER_FLAG_KEY_FRAME else 0)
                    m.writeSampleData(tracks[track]!!, buffer, info)
                }
                extractor.advance()
            }
            m.stop()
            m.release()
            muxer = null
            return insertVideo(tmp, src, name)
        } catch (e: Exception) {
            return -1
        } finally {
            try { muxer?.release() } catch (e: Exception) {}
            extractor.release()
            tmp.delete()
        }
    }

    /**
     * A new photo's or video's row in MediaStore, in `folder` (its original's) where MediaStore takes it: Android puts
     * photos only under DCIM/ and Pictures/, videos under DCIM/, Movies/ and Pictures/, so one beside an original in
     * Download/ goes to the downloads' collection there, and anywhere else refused (another app's folder) into Sergi's
     * own folder. Null if none would take it (each refusal logged).
     */
    private fun insertBeside(folder: String, isVideo: Boolean, values: android.content.ContentValues): Uri? {
        val primary = MediaStore.VOLUME_EXTERNAL_PRIMARY
        val media = if (isVideo) MediaStore.Video.Media.getContentUri(primary) else MediaStore.Images.Media.getContentUri(primary)
        val places = ArrayList<Pair<Uri, String>>()
        places.add(media to folder)
        if (folder.startsWith("Download/")) places.add(MediaStore.Downloads.getContentUri(primary) to folder)
        places.add(media to if (isVideo) "Movies/Sergi/" else "Pictures/Sergi/")
        for ((collection, place) in places.distinct()) {
            try {
                values.put(MediaStore.MediaColumns.RELATIVE_PATH, place)
                activity.contentResolver.insert(collection, values)?.let { return it }
            } catch (e: Exception) {
                android.util.Log.w("gallery", "saving: MediaStore refused $place: ${e.message}")
            }
        }
        return null
    }

    /** `tmp` put in MediaStore next to the video `src` (its folder, its date taken) under `name`: its id, or -1. */
    private fun insertVideo(tmp: File, src: Uri, name: ByteArray): Long {
        val resolver = activity.contentResolver
        var folder = "Movies/Sergi/"
        var taken = System.currentTimeMillis()
        resolver.query(src, arrayOf(MediaStore.MediaColumns.RELATIVE_PATH, MediaStore.MediaColumns.DATE_TAKEN), null, null, null)?.use {
            if (it.moveToFirst()) {
                it.getString(0)?.let { p -> folder = p }
                if (!it.isNull(1)) taken = it.getLong(1)
            }
        }
        val values = android.content.ContentValues().apply {
            put(MediaStore.MediaColumns.DISPLAY_NAME, String(name))
            put(MediaStore.MediaColumns.MIME_TYPE, "video/mp4")
            put(MediaStore.MediaColumns.DATE_TAKEN, taken)
            put(MediaStore.MediaColumns.IS_PENDING, 1)
        }
        val uri = insertBeside(folder, true, values) ?: return -1
        return try {
            resolver.openOutputStream(uri, "w")!!.use { out -> tmp.inputStream().use { it.copyTo(out) } }
            resolver.update(uri, android.content.ContentValues().apply { put(MediaStore.MediaColumns.IS_PENDING, 0) }, null, null)
            ContentUris.parseId(uri)
        } catch (e: Exception) {
            resolver.delete(uri, null, null)
            -1
        }
    }

    /** How far the running export is (0..1), for the editor's bar. */
    @Volatile var exportProgress: Float = 0f

    fun exportProgress(): Float = exportProgress

    /**
     * A video's edit exported with Media3 Transformer (re-encoded): `spec` the edit as JSON (gallery-edit's
     * VideoEdit::to_json: the source's id; its parts, each `in`/`out` ms, `speed`, `volume`; `rotation` degrees
     * clockwise; `mute`), put next to the source under `name`. Its id, or -1. Blocks the caller (a Rust worker).
     */
    @androidx.annotation.OptIn(androidx.media3.common.util.UnstableApi::class)
    fun exportVideo(spec: ByteArray, name: ByteArray): Long {
        val json = org.json.JSONObject(String(spec))
        val src = contentUri(json.getLong("id"), true)
        val rotation = json.optInt("rotation", 0)
        val mute = json.optBoolean("mute", false)
        val parts = json.getJSONArray("parts")
        // the colours: a .cube table (red fastest), as Media3's cube[r][g][b]
        val lut = json.optString("lut", "").takeIf { it.isNotEmpty() }?.let { path ->
            val values = File(path).readLines().filter { it.isNotBlank() && (it[0].isDigit() || it[0] == '-' || it[0] == '.') }
                .map { line -> line.trim().split(Regex("\\s+")).map { Math.round(it.toFloat() * 255f).coerceIn(0, 255) } }
            val n = Math.round(Math.cbrt(values.size.toDouble())).toInt()
            val cube = Array(n) { Array(n) { IntArray(n) } }
            for (b in 0 until n) for (g in 0 until n) for (r in 0 until n) {
                val v = values[(b * n + g) * n + r]
                cube[r][g][b] = android.graphics.Color.rgb(v[0], v[1], v[2])
            }
            androidx.media3.effect.SingleColorLut.createFromCube(cube)
        }
        val items = (0 until parts.length()).map { k ->
            val p = parts.getJSONObject(k)
            val clip = androidx.media3.common.MediaItem.ClippingConfiguration.Builder()
                .setStartPositionMs(p.getLong("in")).setEndPositionMs(p.getLong("out")).build()
            val item = androidx.media3.common.MediaItem.Builder().setUri(src).setClippingConfiguration(clip).build()
            val speed = p.optDouble("speed", 1.0).toFloat()
            val volume = p.optDouble("volume", 1.0).toFloat()
            val video = mutableListOf<androidx.media3.common.Effect>()
            val audio = mutableListOf<androidx.media3.common.audio.AudioProcessor>()
            // (Media3 turns counter-clockwise)
            if (rotation % 360 != 0) {
                video += androidx.media3.effect.ScaleAndRotateTransformation.Builder()
                    .setRotationDegrees(((360 - rotation) % 360).toFloat()).build()
            }
            if (lut != null) video += lut
            if (volume != 1f) {
                val mixer = androidx.media3.common.audio.ChannelMixingAudioProcessor()
                for (channels in 1..8) {
                    mixer.putChannelMixingMatrix(
                        androidx.media3.common.audio.ChannelMixingMatrix.createForConstantGain(channels, channels).scaleBy(volume))
                }
                audio += mixer
            }
            val builder = androidx.media3.transformer.EditedMediaItem.Builder(item)
                .setRemoveAudio(mute)
                .setEffects(androidx.media3.transformer.Effects(audio, video))
            if (speed != 1f) {
                builder.setSpeed(object : androidx.media3.common.audio.SpeedProvider {
                    override fun getSpeed(timeUs: Long): Float = speed
                    override fun getNextSpeedChangeTimeUs(timeUs: Long): Long = androidx.media3.common.C.TIME_UNSET
                })
            }
            builder.build()
        }
        val sequence = androidx.media3.transformer.EditedMediaItemSequence.Builder(items).build()
        // (a colour table works on SDR only: an HDR video is tone-mapped to SDR when its colours change)
        val composition = androidx.media3.transformer.Composition.Builder(sequence).apply {
            if (lut != null) setHdrMode(androidx.media3.transformer.Composition.HDR_MODE_TONE_MAP_HDR_TO_SDR_USING_OPEN_GL)
        }.build()
        val tmp = File(activity.cacheDir, "exported-video.mp4").apply { delete() }
        val thread = android.os.HandlerThread("gallery-export").apply { start() }
        val handler = Handler(thread.looper)
        val done = java.util.concurrent.CountDownLatch(1)
        var ok = false
        exportProgress = 0f
        handler.post {
            // (always HEVC: a phone's Dolby Vision video can't be written back as such by Media3's muxer; its HDR10/HLG
            // base stays when the colours aren't changed)
            val transformer = androidx.media3.transformer.Transformer.Builder(activity)
                .setVideoMimeType(androidx.media3.common.MimeTypes.VIDEO_H265)
                .setLooper(thread.looper)
                .addListener(object : androidx.media3.transformer.Transformer.Listener {
                    override fun onCompleted(c: androidx.media3.transformer.Composition, r: androidx.media3.transformer.ExportResult) {
                        ok = true
                        done.countDown()
                    }
                    override fun onError(c: androidx.media3.transformer.Composition, r: androidx.media3.transformer.ExportResult,
                                         e: androidx.media3.transformer.ExportException) {
                        android.util.Log.w("gallery", "export failed", e)
                        done.countDown()
                    }
                })
                .build()
            transformer.start(composition, tmp.path)
            // its progress, a few times a second
            val holder = androidx.media3.transformer.ProgressHolder()
            val poll = object : Runnable {
                override fun run() {
                    if (done.count == 0L) return
                    if (transformer.getProgress(holder) == androidx.media3.transformer.Transformer.PROGRESS_STATE_AVAILABLE) {
                        exportProgress = holder.progress / 100f
                    }
                    handler.postDelayed(this, 250)
                }
            }
            handler.post(poll)
        }
        done.await()
        thread.quitSafely()
        return try {
            if (ok) insertVideo(tmp, src, name) else -1
        } finally {
            tmp.delete()
        }
    }

    private var pendingOverwrite: Pair<Long, String>? = null

    /** The edit written over the original, after the system's confirmation (nativeRequestResult 104). */
    fun overwrite(srcId: Long, tempPath: ByteArray) {
        pendingOverwrite = srcId to String(tempPath)
        confirm(MediaStore.createWriteRequest(activity.contentResolver, listOf(contentUri(srcId, false))), 104)
    }

    private fun finishOverwrite(ok: Boolean): Boolean {
        val (id, path) = pendingOverwrite ?: return false
        pendingOverwrite = null
        if (!ok) return false
        return try {
            val uri = contentUri(id, false)
            activity.contentResolver.openOutputStream(uri, "wt")!!.use { out ->
                File(path).inputStream().use { it.copyTo(out) }
            }
            // MediaStore keeps the old change time and size until the file is scanned again: the library (and its
            // covers, made per change time) would show the old picture
            val file = activity.contentResolver.query(uri, arrayOf(MediaStore.MediaColumns.DATA), null, null, null)?.use { c ->
                if (c.moveToFirst()) c.getString(0) else null
            }
            if (file != null) android.media.MediaScannerConnection.scanFile(activity, arrayOf(file), null, null)
            true
        } catch (e: Exception) { false }
    }

    // ---- the hidden albums' lock: the phone's own (the system's prompt, no library) ----

    fun phoneLockReady(): Boolean = activity.getSystemService(android.app.KeyguardManager::class.java)?.isDeviceSecure == true

    /** Fingerprint, face, or the phone's PIN, pattern or password; the answer is request 106. */
    fun askPhoneLock(title: ByteArray) {
        activity.runOnUiThread {
            try {
                val allowed = android.hardware.biometrics.BiometricManager.Authenticators.BIOMETRIC_WEAK or
                    android.hardware.biometrics.BiometricManager.Authenticators.DEVICE_CREDENTIAL
                android.hardware.biometrics.BiometricPrompt.Builder(activity)
                    .setTitle(String(title))
                    .setAllowedAuthenticators(allowed)
                    .build()
                    .authenticate(android.os.CancellationSignal(), activity.mainExecutor,
                        object : android.hardware.biometrics.BiometricPrompt.AuthenticationCallback() {
                            override fun onAuthenticationSucceeded(r: android.hardware.biometrics.BiometricPrompt.AuthenticationResult?) =
                                nativeRequestResult(106, true)
                            // (cancelled, too many tries…: a finger not known only shows in the prompt)
                            override fun onAuthenticationError(code: Int, text: CharSequence?) = nativeRequestResult(106, false)
                        })
            } catch (e: Exception) {
                android.util.Log.w("gallery", "the phone's lock couldn't be asked for", e)
                nativeRequestResult(106, false)
            }
        }
    }

    private var systemScreen = false

    /**
     * Gallery opens something of the system's over itself (a delete's question, the share sheet, a permission): it
     * stays readable under it, so its picture among the recent apps is left out instead of blurred (Android 13+).
     */
    fun opensSystemScreen(opens: Boolean) {
        systemScreen = opens
        if (android.os.Build.VERSION.SDK_INT >= 33) activity.setRecentsScreenshotEnabled(!opens)
    }

    /** Gallery is the app in front, or no longer is. */
    fun frontChanged(front: Boolean) {
        if (::activity.isInitialized) nativeFrontChanged(front)
    }

    /** Whether Gallery left the front for something it opened itself. */
    fun isSystemScreenOpen(): Boolean = systemScreen

    /** No screenshots of the window, nor its picture among the recent apps, while `secure`. */
    fun setSecure(secure: Boolean) {
        activity.runOnUiThread {
            val flag = android.view.WindowManager.LayoutParams.FLAG_SECURE
            if (secure) activity.window.addFlags(flag) else activity.window.clearFlags(flag)
        }
    }

    // ---- the hidden albums' encrypted files (app/src/safe.rs) ----

    private const val VAULT_KEY = "gallery-vault"

    /** Where they are kept: the app's own files, left out of backups. */
    fun vaultDir(): ByteArray = File(activity.noBackupFilesDir, "vault").absolutePath.toByteArray()

    fun freeSpace(): Long = activity.noBackupFilesDir.usableSpace

    private fun vaultKey(make: Boolean): java.security.Key? {
        val store = java.security.KeyStore.getInstance("AndroidKeyStore").apply { load(null) }
        store.getKey(VAULT_KEY, null)?.let { return it }
        if (!make) return null
        val purposes = android.security.keystore.KeyProperties.PURPOSE_ENCRYPT or android.security.keystore.KeyProperties.PURPOSE_DECRYPT
        return javax.crypto.KeyGenerator.getInstance("AES", "AndroidKeyStore").apply {
            init(android.security.keystore.KeyGenParameterSpec.Builder(VAULT_KEY, purposes)
                .setBlockModes("GCM").setEncryptionPaddings("NoPadding").setKeySize(256).build())
        }.generateKey()
    }

    /** The master key sealed by a key that never leaves the phone's key store: its 12-byte IV, then the rest; empty if it failed. */
    fun wrapKey(key: ByteArray): ByteArray = try {
        val c = javax.crypto.Cipher.getInstance("AES/GCM/NoPadding")
        c.init(javax.crypto.Cipher.ENCRYPT_MODE, vaultKey(true))
        c.iv + c.doFinal(key)
    } catch (e: Exception) {
        android.util.Log.w("gallery", "the key couldn't be sealed", e)
        ByteArray(0)
    }

    fun unwrapKey(sealed: ByteArray): ByteArray = try {
        val c = javax.crypto.Cipher.getInstance("AES/GCM/NoPadding")
        c.init(javax.crypto.Cipher.DECRYPT_MODE, vaultKey(false)!!, javax.crypto.spec.GCMParameterSpec(128, sealed, 0, 12))
        c.doFinal(sealed, 12, sealed.size - 12)
    } catch (e: Exception) {
        android.util.Log.w("gallery", "the key couldn't be opened", e)
        ByteArray(0)
    }

    /** The file as it is on the disk, its place too: a descriptor; -1 if it is gone for sure, -2 if that can't be told. */
    fun openOriginal(id: Long, isVideo: Boolean, path: ByteArray): Int {
        if (permissionState() != 2 || !hasLocation()) return -2
        val uri = contentUri(id, isVideo)
        try {
            return activity.contentResolver.openFileDescriptor(MediaStore.setRequireOriginal(uri), "r")?.detachFd() ?: -2
        } catch (e: java.io.FileNotFoundException) {
            // looked for below
        } catch (e: Exception) {
            return -2
        }
        return try {
            val all = Bundle().apply {
                putInt(MediaStore.QUERY_ARG_MATCH_TRASHED, MediaStore.MATCH_INCLUDE)
                putInt(MediaStore.QUERY_ARG_MATCH_PENDING, MediaStore.MATCH_INCLUDE)
            }
            val rows = activity.contentResolver.query(uri, arrayOf(MediaStore.MediaColumns._ID), all, null)?.use { it.count } ?: return -2
            if (rows == 0 && !File(String(path)).exists()) -1 else -2
        } catch (e: Exception) { -2 }
    }

    /** The system's question before the originals are deleted for good; its answer is request 107. */
    fun askVaultDelete(rows: ByteArray) {
        try {
            confirm(MediaStore.createDeleteRequest(activity.contentResolver, uris(rows)), 107)
        } catch (e: Exception) {
            nativeRequestResult(107, false)
        }
    }

    /**
     * A new pending file for an item taken out, in its old folder, or in Pictures/Sergi if `toPictures` or if apps
     * can't write to the old one: "descriptor\turi", empty if none could be made.
     */
    fun putBack(path: ByteArray, mime: ByteArray, isVideo: Boolean, toPictures: Boolean, taken: Long): ByteArray {
        @Suppress("DEPRECATION") val root = android.os.Environment.getExternalStorageDirectory().path + "/"
        val old = String(path)
        val primary = MediaStore.VOLUME_EXTERNAL_PRIMARY
        val media = if (isVideo) MediaStore.Video.Media.getContentUri(primary) else MediaStore.Images.Media.getContentUri(primary)
        val places = ArrayList<Pair<Uri, String>>()
        if (!toPictures && old.startsWith(root)) {
            val folder = old.removePrefix(root).substringBeforeLast('/', "") + "/"
            places.add(media to folder)
            if (folder.startsWith("Download/")) places.add(MediaStore.Downloads.getContentUri(primary) to folder)
        }
        places.add(media to "Pictures/Sergi/")
        val resolver = activity.contentResolver
        for ((collection, folder) in places) {
            var uri: Uri? = null
            try {
                uri = resolver.insert(collection, android.content.ContentValues().apply {
                    put(MediaStore.MediaColumns.DISPLAY_NAME, old.substringAfterLast('/'))
                    put(MediaStore.MediaColumns.MIME_TYPE, String(mime))
                    put(MediaStore.MediaColumns.RELATIVE_PATH, folder)
                    if (taken > 0) put(MediaStore.MediaColumns.DATE_TAKEN, taken)
                    put(MediaStore.MediaColumns.IS_PENDING, 1)
                }) ?: continue
                val fd = resolver.openFileDescriptor(uri, "rw")!!.detachFd()
                return "$fd\t$uri".toByteArray()
            } catch (e: Exception) {
                // (a folder of another app's, or not one for this kind of file: the next place)
                try { uri?.let { resolver.delete(it, null, null) } } catch (e: Exception) { }
            }
        }
        return ByteArray(0)
    }

    /** The file taken out is whole: others see it from now on (true if so); or (`keep` false) it is removed. */
    fun putBackDone(place: ByteArray, keep: Boolean): Boolean {
        val uri = Uri.parse(String(place))
        return try {
            if (keep) {
                activity.contentResolver.update(uri,
                    android.content.ContentValues().apply { put(MediaStore.MediaColumns.IS_PENDING, 0) }, null, null) == 1
            } else {
                activity.contentResolver.delete(uri, null, null) == 1
            }
        } catch (e: Exception) { false }
    }

    private val streams by lazy {
        Handler(android.os.HandlerThread("gallery-streams").apply { start() }.looper)
    }

    /** A descriptor whose reads the Rust side answers (an encrypted video, opened piece by piece): for the players. */
    fun openStream(handle: Long, size: Long): Int = try {
        val callback = object : android.os.ProxyFileDescriptorCallback() {
            override fun onGetSize() = size
            override fun onRead(offset: Long, wanted: Int, data: ByteArray): Int {
                val read = nativeVaultRead(handle, offset, wanted) ?: throw android.system.ErrnoException("read", android.system.OsConstants.EIO)
                read.copyInto(data)
                return read.size
            }
            override fun onRelease() = nativeVaultClose(handle)
        }
        activity.getSystemService(android.os.storage.StorageManager::class.java)
            .openProxyFileDescriptor(android.os.ParcelFileDescriptor.MODE_READ_ONLY, callback, streams).detachFd()
    } catch (e: Exception) {
        // (its reader stays: the system may still release it)
        android.util.Log.w("gallery", "an encrypted video couldn't be opened", e)
        -1
    }

    // ---- AirLink (docs/airlink-contract.md) ----

    /** An item Gallery shows now: one of MediaStore's (its uri) or a file of Gallery's own (its path). */
    class Shown(val mediaUri: Uri?, val path: String?, val mime: String, val name: String)

    @Volatile var shown: List<Shown> = emptyList()

    /** What Gallery shows now, rows "M\tid\tI|V\tmime\tname" or "F\tpath\tmime\tname" (the Rust side sets it). */
    fun setShown(rows: ByteArray) {
        shown = String(rows).lineSequence().filter { it.isNotBlank() }.mapNotNull { line ->
            val f = line.split('\t')
            when (f.getOrNull(0)) {
                "M" -> f.getOrNull(1)?.toLongOrNull()?.let { Shown(contentUri(it, f.getOrNull(2) == "V"), null, f.getOrElse(3) { "" }, f.getOrElse(4) { "" }) }
                "F" -> Shown(null, f.getOrNull(1), f.getOrElse(2) { "" }, f.getOrElse(3) { "" })
                else -> null
            }
        }.toList()
    }

    /** AirLink's status and computers as rows (gallery-index's airlink.rs reads them); empty if AirLink isn't there. */
    fun airlinkStatus(): ByteArray {
        val out = StringBuilder()
        try {
            val resolver = activity.contentResolver
            resolver.query(Uri.parse("content://com.plyg.airlink.api/status"), null, null, null, null)?.use { c ->
                if (!c.moveToFirst()) return ByteArray(0)
                val version = c.getInt(c.getColumnIndexOrThrow("api_version"))
                val target = c.getColumnIndex("fling_target").let { if (it < 0 || c.isNull(it)) "" else c.getString(it) }
                out.append(version).append('\t').append(clean(target)).append('\t').append('\n')
            } ?: return ByteArray(0)
            resolver.query(Uri.parse("content://com.plyg.airlink.api/devices"), null, null, null, null)?.use { c ->
                while (c.moveToNext()) {
                    val text = { name: String -> clean(c.getString(c.getColumnIndexOrThrow(name))) }
                    val flag = { name: String -> c.getInt(c.getColumnIndexOrThrow(name)) }
                    out.append(text("id")).append('\t').append(text("name")).append('\t').append(text("platform"))
                        .append('\t').append(flag("online")).append('\t').append(flag("takes_fling")).append('\n')
                }
            }
        } catch (e: Exception) {
            return ByteArray(0)
        }
        return out.toString().toByteArray()
    }

    /** Sends the items (rows "id\tI|V") to a computer through AirLink; empty `deviceId`: AirLink's fling target. */
    fun sendToComputer(rows: ByteArray, deviceId: ByteArray) {
        val list = uris(rows)
        if (list.isEmpty()) return
        val intent = android.content.Intent("com.plyg.airlink.action.SEND_TO_DEVICE")
            .setPackage("com.plyg.airlink")
            .addFlags(android.content.Intent.FLAG_GRANT_READ_URI_PERMISSION)
        if (list.size == 1) intent.putExtra(android.content.Intent.EXTRA_STREAM, list[0])
        else intent.putParcelableArrayListExtra(android.content.Intent.EXTRA_STREAM, ArrayList(list))
        val clip = android.content.ClipData.newRawUri(null, list[0])
        list.drop(1).forEach { clip.addItem(android.content.ClipData.Item(it)) }
        intent.clipData = clip
        val id = String(deviceId)
        if (id.isNotEmpty()) intent.putExtra("com.plyg.airlink.extra.DEVICE_ID", id)
        activity.runOnUiThread {
            try {
                @Suppress("DEPRECATION") activity.startActivityForResult(intent, 105)
            } catch (e: Exception) {
                nativeRequestResult(105, false)
            }
        }
    }

    /** The item in another app (a video in the system's player, until Plan 2's own). */
    fun viewExternal(id: Long, isVideo: Boolean) = viewElsewhere(contentUri(id, isVideo), if (isVideo) "video/*" else "image/*")

    /** `uri` in another app, never this one (it may be the default for photos and videos). */
    /** The system's "use as" (wallpaper, contact photo…) for a photo of MediaStore's. */
    fun setAs(id: Long) {
        val uri = contentUri(id, false)
        val intent = android.content.Intent(android.content.Intent.ACTION_ATTACH_DATA)
            .setDataAndType(uri, activity.contentResolver.getType(uri) ?: "image/*")
            .putExtra("mimeType", "image/*")
            .addFlags(android.content.Intent.FLAG_GRANT_READ_URI_PERMISSION)
        try {
            activity.startActivity(android.content.Intent.createChooser(intent, null))
        } catch (e: Exception) {
            // nothing to set it with
        }
    }

    private fun viewElsewhere(uri: Uri, mime: String) {
        val intent = android.content.Intent(android.content.Intent.ACTION_VIEW)
            .setDataAndType(uri, mime)
            .addFlags(android.content.Intent.FLAG_GRANT_READ_URI_PERMISSION)
        val chooser = android.content.Intent.createChooser(intent, null).putExtra(
            android.content.Intent.EXTRA_EXCLUDE_COMPONENTS,
            arrayOf(android.content.ComponentName(activity, MainActivity::class.java)))
        activity.runOnUiThread {
            try { activity.startActivity(chooser) } catch (e: android.content.ActivityNotFoundException) { }
        }
    }

    // ---- opened from another app (ACTION_VIEW) ----

    private var openedUri: Uri? = null

    /**
     * A photo or video another app asked this one to show. One of the library's (MediaStore's, readable): the viewer
     * on it. Else a photo is copied into the cache and shown alone; a video goes on to a player (until Plan 2's own).
     */
    fun handleIntent(intent: android.content.Intent?) {
        if (intent?.action != android.content.Intent.ACTION_VIEW) return
        val uri = intent.data ?: return
        val mime = intent.type ?: activity.contentResolver.getType(uri) ?: ""
        val video = mime.startsWith("video/")
        if (video) {
            // Played at once in Gallery's player, from the file another app gave (mpv reads the descriptor, closes it).
            val name = clean(queryName(uri) ?: "video")
            val fd = try {
                activity.contentResolver.openFileDescriptor(uri, "r")?.detachFd()
            } catch (e: Exception) { null }
            if (fd != null) nativeOpenVideo(fd, name.toByteArray()) else viewElsewhere(uri, mime)
            return
        }
        // (a MediaStore item's uri: content://media/external…/<id>; the photo picker's, content://media/picker/…,
        // carries an id of its own: it is opened as a file)
        val inMediaStore = uri.authority == MediaStore.AUTHORITY && uri.pathSegments.firstOrNull()?.startsWith("external") == true
        if (inMediaStore && permissionState() == 2) {
            uri.lastPathSegment?.toLongOrNull()?.let { nativeOpenMedia(it); return }
        }
        openedUri = uri
        Thread({
            val name = clean(queryName(uri) ?: "photo")
            val dir = File(activity.cacheDir, "opened").apply { deleteRecursively(); mkdirs() }
            val out = File(dir, name)
            val ok = try {
                activity.contentResolver.openInputStream(uri)?.use { input -> out.outputStream().use { input.copyTo(it) } } != null
            } catch (e: Exception) { false }
            if (ok) activity.runOnUiThread { nativeOpenFile(out.absolutePath.toByteArray(), mime.toByteArray()) }
        }, "gallery-open").start()
    }

    private fun queryName(uri: Uri): String? = try {
        activity.contentResolver.query(uri, arrayOf(android.provider.OpenableColumns.DISPLAY_NAME), null, null, null)
            ?.use { if (it.moveToFirst()) it.getString(0) else null }
    } catch (e: Exception) { null } ?: uri.lastPathSegment

    /** Shares the photo opened from another app (its own uri). */
    fun shareOpened() {
        val uri = openedUri ?: return
        val intent = android.content.Intent(android.content.Intent.ACTION_SEND)
            .putExtra(android.content.Intent.EXTRA_STREAM, uri)
            .setType(activity.contentResolver.getType(uri) ?: "image/*")
            .addFlags(android.content.Intent.FLAG_GRANT_READ_URI_PERMISSION)
        activity.runOnUiThread { activity.startActivity(android.content.Intent.createChooser(intent, null)) }
    }

    /** The AI models' folder (the app's own external files: models are pushed or downloaded there). */
    fun modelsDir(): ByteArray =
        File(activity.getExternalFilesDir(null) ?: activity.filesDir, "models").apply { mkdirs() }.absolutePath.toByteArray()

    /**
     * Downloads `url` to `path` (a `.part` file), going on from what is there already (an HTTP range): true once the
     * whole file is there. On the caller's thread (a worker of the Rust side). Only the AI models are downloaded.
     */
    fun download(url: ByteArray, path: ByteArray): Boolean = try {
        val file = File(String(path))
        val have = if (file.exists()) file.length() else 0L
        val conn = (java.net.URL(String(url)).openConnection() as java.net.HttpURLConnection).apply {
            connectTimeout = 15_000
            readTimeout = 30_000
            instanceFollowRedirects = true
            if (have > 0) setRequestProperty("Range", "bytes=$have-")
        }
        try {
            val code = conn.responseCode
            val append = code == 206
            when {
                code == 416 -> true // (already all there)
                code != 200 && code != 206 -> false
                else -> {
                    java.io.FileOutputStream(file, append).use { out -> conn.inputStream.use { it.copyTo(out, 1 shl 16) } }
                    true
                }
            }
        } finally {
            conn.disconnect()
        }
    } catch (e: Exception) {
        false
    }

    /** The app's cache folder (the thumbnails' cache goes in it). */
    fun cacheDir(): ByteArray = activity.cacheDir.absolutePath.toByteArray()

    /** The app's own lasting files (what the user chose: pinned albums). */
    fun filesDir(): ByteArray = activity.filesDir.absolutePath.toByteArray()

    /** This phone's make and model code, then its name as sold ("Xiaomi 14 Ultra"; the model code if none), a tab between. */
    fun deviceName(): ByteArray {
        val sold = try {
            val get = Class.forName("android.os.SystemProperties").getMethod("get", String::class.java)
            listOf("ro.product.marketname", "ro.product.vendor.marketname").map { get.invoke(null, it) as String }.firstOrNull { it.isNotBlank() }
        } catch (e: Exception) { null }
        val model = android.os.Build.MODEL
        val code = if (model.startsWith(android.os.Build.MANUFACTURER, ignoreCase = true)) model else "${android.os.Build.MANUFACTURER} $model"
        return "$code\t${sold ?: model}".toByteArray()
    }

    @JvmStatic private external fun nativeInit(bridge: GalleryBridge)
    @JvmStatic private external fun nativeMediaChanged()
    @JvmStatic private external fun nativeFrontChanged(front: Boolean)
    @JvmStatic private external fun nativeRequestResult(requestCode: Int, ok: Boolean)
    @JvmStatic private external fun nativeOpenMedia(id: Long)
    @JvmStatic private external fun nativeOpenFile(path: ByteArray, mime: ByteArray)
    @JvmStatic private external fun nativeOpenVideo(fd: Int, name: ByteArray)
    @JvmStatic private external fun nativeTransferChanged(id: ByteArray)
    @JvmStatic private external fun nativeVaultRead(handle: Long, offset: Long, size: Int): ByteArray?
    @JvmStatic private external fun nativeVaultClose(handle: Long)
}
