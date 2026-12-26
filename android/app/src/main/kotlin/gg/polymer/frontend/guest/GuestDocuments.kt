package gg.polymer.frontend.guest

import android.content.Context
import android.content.Intent
import android.database.Cursor
import android.database.MatrixCursor
import android.net.Uri
import android.os.CancellationSignal
import android.os.ParcelFileDescriptor
import android.provider.DocumentsContract.Document
import android.provider.DocumentsContract.Root
import android.provider.DocumentsProvider
import android.webkit.MimeTypeMap
import gg.polymer.frontend.BuildConfig
import java.io.File
import java.io.FileNotFoundException
import java.io.IOException

/**
 * Serves a guest's VFS paths as documents, for emulators that keep their data in a document tree. A
 * document's ID is its path, which must lie under the session's VFS endpoint. The provider runs in each
 * guest's own process, where its file access goes through that guest's VFS.
 */
class GuestDocuments : DocumentsProvider() {
    /** The session's VFS endpoint, or null outside a guest's process. */
    private val root: File? by lazy { GuestSlot.current?.let { File(it.assignment.endpoint).normalize() } }

    override fun onCreate() = true

    override fun queryRoots(projection: Array<String>?): Cursor = MatrixCursor(projection ?: ROOT_COLUMNS)

    override fun queryDocument(documentId: String, projection: Array<String>?): Cursor =
        MatrixCursor(projection ?: DOCUMENT_COLUMNS).apply { row(existing(documentId)) }

    override fun queryChildDocuments(parentDocumentId: String, projection: Array<String>?, sortOrder: String?): Cursor =
        MatrixCursor(projection ?: DOCUMENT_COLUMNS).apply {
            existing(parentDocumentId).listFiles()?.forEach { row(it) }
        }

    override fun openDocument(documentId: String, mode: String, signal: CancellationSignal?): ParcelFileDescriptor =
        ParcelFileDescriptor.open(document(documentId), ParcelFileDescriptor.parseMode(mode))

    override fun createDocument(parentDocumentId: String, mimeType: String, displayName: String): String {
        val file = confined(File(existing(parentDocumentId), displayName))
        val created = try {
            if (mimeType == Document.MIME_TYPE_DIR) file.mkdir() else file.createNewFile()
        } catch (e: IOException) {
            throw FileNotFoundException("cannot create $file").apply { initCause(e) }
        }
        if (!created) {
            throw FileNotFoundException("cannot create $file")
        }
        return file.path
    }

    override fun deleteDocument(documentId: String) {
        existing(documentId).deleteTree()
    }

    override fun renameDocument(documentId: String, displayName: String): String {
        val file = existing(documentId)
        return file.move(confined(File(file.parentFile, displayName)))
    }

    override fun moveDocument(sourceDocumentId: String, sourceParentDocumentId: String, targetParentDocumentId: String): String {
        val file = existing(sourceDocumentId)
        return file.move(File(existing(targetParentDocumentId), file.name))
    }

    override fun isChildDocument(parentDocumentId: String, documentId: String): Boolean = try {
        document(documentId).startsWith(document(parentDocumentId))
    } catch (_: FileNotFoundException) {
        false
    }

    /** The file [documentId] names, which must lie under [root]. */
    private fun document(documentId: String): File = confined(File(documentId))

    /** [file] with `.` and `..` resolved, when it lies under [root]. */
    private fun confined(file: File): File {
        val root = root ?: throw FileNotFoundException("$file is no guest's")
        val normal = file.normalize()
        if (!normal.isAbsolute || !normal.startsWith(root)) {
            throw FileNotFoundException("$file is outside $root")
        }
        return normal
    }

    private fun existing(documentId: String): File =
        document(documentId).takeIf { it.exists() } ?: throw FileNotFoundException(documentId)

    companion object {
        const val AUTHORITY = BuildConfig.APPLICATION_ID + ".documents"

        /** The launch intent's extra listing document tree URIs the guest holds persistable read and write grants to before it starts. */
        const val EXTRA_GRANTS = "gg.polymer.frontend.guest.GRANTS"

        private val ROOT_COLUMNS = arrayOf(Root.COLUMN_ROOT_ID, Root.COLUMN_DOCUMENT_ID, Root.COLUMN_TITLE, Root.COLUMN_FLAGS)
        private val DOCUMENT_COLUMNS = arrayOf(
            Document.COLUMN_DOCUMENT_ID, Document.COLUMN_DISPLAY_NAME, Document.COLUMN_MIME_TYPE,
            Document.COLUMN_SIZE, Document.COLUMN_LAST_MODIFIED, Document.COLUMN_FLAGS,
        )

        /** Grants the host's package persistable access to each tree URI the launch intent lists, as a document tree picker would. */
        fun grant(context: Context, intent: Intent) {
            val flags = Intent.FLAG_GRANT_READ_URI_PERMISSION or Intent.FLAG_GRANT_WRITE_URI_PERMISSION or
                Intent.FLAG_GRANT_PERSISTABLE_URI_PERMISSION
            for (grant in intent.getStringArrayExtra(EXTRA_GRANTS).orEmpty()) {
                val uri = Uri.parse(grant)
                require(uri.authority == AUTHORITY) { "$EXTRA_GRANTS lists $grant, which $AUTHORITY does not serve" }
                context.grantUriPermission(GuestSlot.HOST_PACKAGE, uri, flags)
            }
        }

        private fun File.move(to: File): String {
            if (!renameTo(to)) {
                throw FileNotFoundException("cannot move $this to $to")
            }
            return to.path
        }

        private fun File.deleteTree() {
            listFiles()?.forEach { it.deleteTree() }
            if (!delete()) {
                throw FileNotFoundException("cannot delete $this")
            }
        }

        private fun MatrixCursor.row(file: File) {
            val directory = file.isDirectory
            val flags = Document.FLAG_SUPPORTS_DELETE or Document.FLAG_SUPPORTS_RENAME or Document.FLAG_SUPPORTS_MOVE or
                if (directory) Document.FLAG_DIR_SUPPORTS_CREATE else Document.FLAG_SUPPORTS_WRITE
            newRow()
                .add(Document.COLUMN_DOCUMENT_ID, file.path)
                .add(Document.COLUMN_DISPLAY_NAME, file.name)
                .add(Document.COLUMN_MIME_TYPE, if (directory) Document.MIME_TYPE_DIR else mimeType(file.name))
                .add(Document.COLUMN_SIZE, if (directory) null else file.length())
                .add(Document.COLUMN_LAST_MODIFIED, file.lastModified())
                .add(Document.COLUMN_FLAGS, flags)
        }

        private fun mimeType(name: String): String =
            name.substringAfterLast('.', "").takeIf { it.isNotEmpty() }
                ?.let { MimeTypeMap.getSingleton().getMimeTypeFromExtension(it.lowercase()) }
                ?: "application/octet-stream"
    }
}
