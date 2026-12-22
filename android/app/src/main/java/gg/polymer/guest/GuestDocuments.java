package gg.polymer.guest;

import android.content.Context;
import android.content.Intent;
import android.database.Cursor;
import android.database.MatrixCursor;
import android.net.Uri;
import android.os.CancellationSignal;
import android.os.ParcelFileDescriptor;
import android.provider.DocumentsContract.Document;
import android.provider.DocumentsContract.Root;
import android.provider.DocumentsProvider;
import android.webkit.MimeTypeMap;

import java.io.File;
import java.io.FileNotFoundException;
import java.io.IOException;

/**
 * Serves a guest's VFS paths as documents, for emulators that keep their data in a document tree. A
 * document's ID is its path. The provider runs in each guest's own process, where its file access goes
 * through that guest's VFS.
 */
public final class GuestDocuments extends DocumentsProvider {
    static final String AUTHORITY = "gg.polymer.documents";
    /** The launch intent's extra listing document tree URIs the guest holds persistable read and write grants to before it starts. */
    static final String EXTRA_GRANTS = "gg.polymer.guest.GRANTS";

    private static final String[] ROOT_COLUMNS = {Root.COLUMN_ROOT_ID, Root.COLUMN_DOCUMENT_ID, Root.COLUMN_TITLE, Root.COLUMN_FLAGS};
    private static final String[] DOCUMENT_COLUMNS = {
            Document.COLUMN_DOCUMENT_ID, Document.COLUMN_DISPLAY_NAME, Document.COLUMN_MIME_TYPE,
            Document.COLUMN_SIZE, Document.COLUMN_LAST_MODIFIED, Document.COLUMN_FLAGS,
    };

    /** Grants the host's package persistable access to each tree URI the launch intent lists, as a document tree picker would. */
    static void grant(Context context, Intent intent) {
        String[] grants = intent.getStringArrayExtra(EXTRA_GRANTS);
        if (grants == null) {
            return;
        }
        int flags = Intent.FLAG_GRANT_READ_URI_PERMISSION | Intent.FLAG_GRANT_WRITE_URI_PERMISSION | Intent.FLAG_GRANT_PERSISTABLE_URI_PERMISSION;
        for (String grant : grants) {
            Uri uri = Uri.parse(grant);
            if (!AUTHORITY.equals(uri.getAuthority())) {
                throw new IllegalArgumentException(EXTRA_GRANTS + " lists " + grant + ", which " + AUTHORITY + " does not serve");
            }
            context.grantUriPermission(GuestSlot.HOST_PACKAGE, uri, flags);
        }
    }

    @Override
    public boolean onCreate() {
        return true;
    }

    @Override
    public Cursor queryRoots(String[] projection) {
        return new MatrixCursor(projection == null ? ROOT_COLUMNS : projection);
    }

    @Override
    public Cursor queryDocument(String documentId, String[] projection) throws FileNotFoundException {
        MatrixCursor cursor = new MatrixCursor(projection == null ? DOCUMENT_COLUMNS : projection);
        row(cursor, existing(documentId));
        return cursor;
    }

    @Override
    public Cursor queryChildDocuments(String parentDocumentId, String[] projection, String sortOrder) throws FileNotFoundException {
        MatrixCursor cursor = new MatrixCursor(projection == null ? DOCUMENT_COLUMNS : projection);
        File[] children = existing(parentDocumentId).listFiles();
        if (children != null) {
            for (File child : children) {
                row(cursor, child);
            }
        }
        return cursor;
    }

    @Override
    public ParcelFileDescriptor openDocument(String documentId, String mode, CancellationSignal signal) throws FileNotFoundException {
        return ParcelFileDescriptor.open(new File(documentId), ParcelFileDescriptor.parseMode(mode));
    }

    @Override
    public String createDocument(String parentDocumentId, String mimeType, String displayName) throws FileNotFoundException {
        File file = new File(existing(parentDocumentId), displayName);
        try {
            boolean created = Document.MIME_TYPE_DIR.equals(mimeType) ? file.mkdir() : file.createNewFile();
            if (!created) {
                throw new FileNotFoundException("cannot create " + file);
            }
        } catch (IOException e) {
            throw (FileNotFoundException) new FileNotFoundException("cannot create " + file).initCause(e);
        }
        return file.getPath();
    }

    @Override
    public void deleteDocument(String documentId) throws FileNotFoundException {
        delete(existing(documentId));
    }

    @Override
    public String renameDocument(String documentId, String displayName) throws FileNotFoundException {
        File file = existing(documentId);
        return move(file, new File(file.getParentFile(), displayName));
    }

    @Override
    public String moveDocument(String sourceDocumentId, String sourceParentDocumentId, String targetParentDocumentId) throws FileNotFoundException {
        File file = existing(sourceDocumentId);
        return move(file, new File(existing(targetParentDocumentId), file.getName()));
    }

    @Override
    public boolean isChildDocument(String parentDocumentId, String documentId) {
        return documentId.startsWith(parentDocumentId.endsWith("/") ? parentDocumentId : parentDocumentId + "/");
    }

    private static File existing(String documentId) throws FileNotFoundException {
        File file = new File(documentId);
        if (!file.exists()) {
            throw new FileNotFoundException(documentId);
        }
        return file;
    }

    private static String move(File from, File to) throws FileNotFoundException {
        if (!from.renameTo(to)) {
            throw new FileNotFoundException("cannot move " + from + " to " + to);
        }
        return to.getPath();
    }

    private static void delete(File file) throws FileNotFoundException {
        File[] children = file.listFiles();
        if (children != null) {
            for (File child : children) {
                delete(child);
            }
        }
        if (!file.delete()) {
            throw new FileNotFoundException("cannot delete " + file);
        }
    }

    private static void row(MatrixCursor cursor, File file) {
        boolean directory = file.isDirectory();
        int flags = Document.FLAG_SUPPORTS_DELETE | Document.FLAG_SUPPORTS_RENAME | Document.FLAG_SUPPORTS_MOVE
                | (directory ? Document.FLAG_DIR_SUPPORTS_CREATE : Document.FLAG_SUPPORTS_WRITE);
        cursor.newRow()
                .add(Document.COLUMN_DOCUMENT_ID, file.getPath())
                .add(Document.COLUMN_DISPLAY_NAME, file.getName())
                .add(Document.COLUMN_MIME_TYPE, directory ? Document.MIME_TYPE_DIR : mimeType(file.getName()))
                .add(Document.COLUMN_SIZE, directory ? null : file.length())
                .add(Document.COLUMN_LAST_MODIFIED, file.lastModified())
                .add(Document.COLUMN_FLAGS, flags);
    }

    private static String mimeType(String name) {
        int dot = name.lastIndexOf('.');
        String type = dot < 0 ? null : MimeTypeMap.getSingleton().getMimeTypeFromExtension(name.substring(dot + 1).toLowerCase());
        return type == null ? "application/octet-stream" : type;
    }
}
