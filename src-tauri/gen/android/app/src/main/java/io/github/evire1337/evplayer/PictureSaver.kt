package io.github.evire1337.evplayer

import android.Manifest
import android.content.ContentValues
import android.content.Context
import android.content.pm.PackageManager
import android.media.MediaScannerConnection
import android.os.Build
import android.os.Environment
import android.provider.MediaStore
import android.util.Base64
import java.io.File
import java.io.IOException

/**
 * Pictures the page makes («Итоги года»), put where the gallery shows them: the EvPlayer album
 * in Pictures. From Android 10 an app may add its own pictures without asking; before that the
 * whole storage is one permission, asked for on the first picture.
 */
object PictureSaver {
  private const val ALBUM = "EvPlayer"
  private const val MIME = "image/png"

  /** "" when the picture is in the gallery, else the reason in words for the page to show */
  fun save(context: Context, name: String, base64: String): String {
    return try {
      val bytes = Base64.decode(base64, Base64.DEFAULT)
      // the name comes from the page: only a file name, never a path
      val file = File(name).name
      if (Build.VERSION.SDK_INT >= Build.VERSION_CODES.Q) {
        toGallery(context, file, bytes)
        ""
      } else if (context.checkSelfPermission(Manifest.permission.WRITE_EXTERNAL_STORAGE) == PackageManager.PERMISSION_GRANTED) {
        toFolder(context, file, bytes)
        ""
      } else {
        MainActivity.askToSaveFiles()
        "Разрешите доступ к памяти и нажмите ещё раз"
      }
    } catch (e: Exception) {
      "Не получилось сохранить картинку: ${e.message ?: e.javaClass.simpleName}"
    }
  }

  private fun toGallery(context: Context, name: String, bytes: ByteArray) {
    if (Build.VERSION.SDK_INT < Build.VERSION_CODES.Q) return
    val resolver = context.contentResolver
    val values = ContentValues().apply {
      put(MediaStore.Images.Media.DISPLAY_NAME, name)
      put(MediaStore.Images.Media.MIME_TYPE, MIME)
      put(MediaStore.Images.Media.RELATIVE_PATH, "${Environment.DIRECTORY_PICTURES}/$ALBUM")
      // hidden from the gallery until it is whole
      put(MediaStore.Images.Media.IS_PENDING, 1)
    }
    val uri = resolver.insert(MediaStore.Images.Media.EXTERNAL_CONTENT_URI, values) ?: throw IOException("галерея не отвечает")
    try {
      val output = resolver.openOutputStream(uri) ?: throw IOException("галерея не отвечает")
      output.use { it.write(bytes) }
      resolver.update(uri, ContentValues().apply { put(MediaStore.Images.Media.IS_PENDING, 0) }, null, null)
    } catch (e: Exception) {
      // no half-written picture is left behind
      resolver.delete(uri, null, null)
      throw e
    }
  }

  @Suppress("DEPRECATION")
  private fun toFolder(context: Context, name: String, bytes: ByteArray) {
    val folder = File(Environment.getExternalStoragePublicDirectory(Environment.DIRECTORY_PICTURES), ALBUM)
    if (!folder.isDirectory && !folder.mkdirs()) throw IOException("нет папки для картинок")
    val file = File(folder, name)
    file.writeBytes(bytes)
    MediaScannerConnection.scanFile(context, arrayOf(file.path), arrayOf(MIME), null)
  }
}
