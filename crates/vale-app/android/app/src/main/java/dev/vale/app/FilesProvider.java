package dev.vale.app;

import android.content.Context;
import android.database.Cursor;
import android.database.MatrixCursor;
import android.net.Uri;
import android.os.CancellationSignal;
import android.os.Handler;
import android.os.HandlerThread;
import android.os.ParcelFileDescriptor;
import android.provider.DocumentsContract;
import android.provider.DocumentsContract.Document;
import android.provider.DocumentsContract.Root;
import android.provider.DocumentsProvider;
import android.util.Log;

import java.io.File;
import java.io.FileNotFoundException;
import java.io.IOException;

/**
 * Shows the projects folder in the Files app as the location "Vale". The Rust
 * module `documents` has the rules. The ID of a document is the name of its
 * file, and the folder has the ID ROOT.
 */
public class FilesProvider extends DocumentsProvider {
    private static final String AUTHORITY = "dev.vale.app.documents";
    private static final String ROOT = "root";

    // The kind of a world that is not open, from `nativeFind`.
    private static final int WORLD = 0;

    private static final String[] ROOT_COLUMNS = {
        Root.COLUMN_ROOT_ID, Root.COLUMN_DOCUMENT_ID, Root.COLUMN_TITLE,
        Root.COLUMN_ICON, Root.COLUMN_FLAGS,
    };
    private static final String[] DOCUMENT_COLUMNS = {
        Document.COLUMN_DOCUMENT_ID, Document.COLUMN_DISPLAY_NAME, Document.COLUMN_MIME_TYPE,
        Document.COLUMN_SIZE, Document.COLUMN_LAST_MODIFIED, Document.COLUMN_FLAGS,
    };

    static {
        System.loadLibrary("vale_android");
    }

    /** The thread that ends each write. The main thread can wait for the app. */
    private Handler writes;

    private static native void nativeStart(String dir) throws FileNotFoundException;

    private static native String[] nativeList() throws FileNotFoundException;

    private static native long[] nativeFind(String id) throws FileNotFoundException;

    private static native String nativeCreate(String name) throws FileNotFoundException;

    private static native String nativeRename(String id, String name) throws FileNotFoundException;

    private static native void nativeDelete(String id) throws FileNotFoundException;

    private static native String nativeRead(String id) throws FileNotFoundException;

    private static native String nativeStartWrite(String id, boolean keep)
            throws FileNotFoundException;

    private static native void nativeEndWrite(String id, String path, boolean complete)
            throws FileNotFoundException;

    static Uri uri(String id) {
        return DocumentsContract.buildDocumentUri(AUTHORITY, id);
    }

    /** The location "Vale" in the file browser of Android. */
    static Uri rootUri() {
        return DocumentsContract.buildRootUri(AUTHORITY, ROOT);
    }

    /** Tells the Files app to read the list again. */
    static void notifyChange(Context context) {
        Uri list = DocumentsContract.buildChildDocumentsUri(AUTHORITY, ROOT);
        context.getContentResolver().notifyChange(list, null);
    }

    static String type(String id) {
        if (id.endsWith(".txt")) {
            return "text/plain";
        }
        // Android has no type for a GeoPackage. With another type, a copy can
        // get a second extension.
        return id.endsWith(".json") ? "application/json" : "application/octet-stream";
    }

    @Override
    public boolean onCreate() {
        try {
            nativeStart(getContext().getFilesDir().getAbsolutePath());
        } catch (FileNotFoundException e) {
            Log.e("Vale", "The files provider did not start", e);
        }
        HandlerThread thread = new HandlerThread("vale-files");
        thread.start();
        writes = new Handler(thread.getLooper());
        return true;
    }

    @Override
    public Cursor queryRoots(String[] projection) {
        MatrixCursor cursor = new MatrixCursor(projection != null ? projection : ROOT_COLUMNS);
        cursor.newRow()
                .add(Root.COLUMN_ROOT_ID, ROOT)
                .add(Root.COLUMN_DOCUMENT_ID, ROOT)
                .add(Root.COLUMN_TITLE, "Vale")
                .add(Root.COLUMN_ICON, R.mipmap.ic_launcher)
                .add(Root.COLUMN_FLAGS, Root.FLAG_LOCAL_ONLY | Root.FLAG_SUPPORTS_CREATE);
        return cursor;
    }

    @Override
    public Cursor queryDocument(String id, String[] projection) throws FileNotFoundException {
        MatrixCursor cursor = new MatrixCursor(projection != null ? projection : DOCUMENT_COLUMNS);
        if (id.equals(ROOT)) {
            cursor.newRow()
                    .add(Document.COLUMN_DOCUMENT_ID, ROOT)
                    .add(Document.COLUMN_DISPLAY_NAME, "Vale")
                    .add(Document.COLUMN_MIME_TYPE, Document.MIME_TYPE_DIR)
                    .add(Document.COLUMN_FLAGS, Document.FLAG_DIR_SUPPORTS_CREATE);
        } else {
            addDocument(cursor, id);
        }
        return cursor;
    }

    @Override
    public Cursor queryChildDocuments(String parent, String[] projection, String order)
            throws FileNotFoundException {
        checkRoot(parent);
        MatrixCursor cursor = new MatrixCursor(projection != null ? projection : DOCUMENT_COLUMNS);
        for (String id : nativeList()) {
            try {
                addDocument(cursor, id);
            } catch (FileNotFoundException e) {
                // The file went away after the read of the list.
            }
        }
        cursor.setNotificationUri(
                getContext().getContentResolver(),
                DocumentsContract.buildChildDocumentsUri(AUTHORITY, ROOT));
        return cursor;
    }

    private static void addDocument(MatrixCursor cursor, String id) throws FileNotFoundException {
        long[] document = nativeFind(id);
        int flags = 0;
        if (document[0] == WORLD) {
            flags = Document.FLAG_SUPPORTS_WRITE
                    | Document.FLAG_SUPPORTS_DELETE
                    | Document.FLAG_SUPPORTS_RENAME;
        }
        cursor.newRow()
                .add(Document.COLUMN_DOCUMENT_ID, id)
                .add(Document.COLUMN_DISPLAY_NAME, id)
                .add(Document.COLUMN_MIME_TYPE, type(id))
                .add(Document.COLUMN_SIZE, document[1])
                .add(Document.COLUMN_LAST_MODIFIED, document[2])
                .add(Document.COLUMN_FLAGS, flags);
    }

    private static void checkRoot(String id) throws FileNotFoundException {
        if (!ROOT.equals(id)) {
            throw new FileNotFoundException("no folder " + id);
        }
    }

    @Override
    public String createDocument(String parent, String type, String name)
            throws FileNotFoundException {
        checkRoot(parent);
        return nativeCreate(name);
    }

    @Override
    public String renameDocument(String id, String name) throws FileNotFoundException {
        String renamed = nativeRename(id, name);
        notifyChange(getContext());
        return renamed;
    }

    @Override
    public void deleteDocument(String id) throws FileNotFoundException {
        nativeDelete(id);
        revokeDocumentPermission(id);
        notifyChange(getContext());
    }

    @Override
    public ParcelFileDescriptor openDocument(String id, String mode, CancellationSignal signal)
            throws FileNotFoundException {
        int bits = ParcelFileDescriptor.parseMode(mode);
        if (bits == ParcelFileDescriptor.MODE_READ_ONLY) {
            File copy = new File(nativeRead(id));
            try {
                return ParcelFileDescriptor.open(copy, bits);
            } finally {
                // The open file stays until the other app closes it.
                copy.delete();
            }
        }
        boolean keep = (bits & ParcelFileDescriptor.MODE_TRUNCATE) == 0;
        String path = nativeStartWrite(id, keep);
        try {
            return ParcelFileDescriptor.open(
                    new File(path), bits, writes, error -> endWrite(id, path, error));
        } catch (IOException e) {
            nativeEndWrite(id, path, false);
            throw new FileNotFoundException(e.getMessage());
        }
    }

    private void endWrite(String id, String path, IOException error) {
        // An app that detaches the file goes on with its write after this call.
        // The file keeps its content after the move to the projects folder.
        boolean complete = error == null
                || error instanceof ParcelFileDescriptor.FileDescriptorDetachedException;
        try {
            nativeEndWrite(id, path, complete);
        } catch (FileNotFoundException e) {
            Log.e("Vale", "The write of a document failed", e);
        }
        notifyChange(getContext());
    }
}
