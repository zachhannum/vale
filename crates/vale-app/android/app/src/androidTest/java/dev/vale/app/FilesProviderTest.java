package dev.vale.app;

import static org.junit.Assert.assertArrayEquals;
import static org.junit.Assert.assertEquals;
import static org.junit.Assert.assertFalse;
import static org.junit.Assert.assertThrows;
import static org.junit.Assert.assertTrue;

import android.content.ContentResolver;
import android.content.Context;
import android.database.Cursor;
import android.net.Uri;
import android.provider.DocumentsContract;

import androidx.test.ext.junit.runners.AndroidJUnit4;
import androidx.test.platform.app.InstrumentationRegistry;

import org.junit.Test;
import org.junit.runner.RunWith;

import java.io.FileNotFoundException;
import java.io.InputStream;
import java.io.OutputStream;
import java.nio.file.Files;
import java.nio.file.Path;
import java.util.ArrayList;
import java.util.List;

/** Uses the provider as the Files app does. */
@RunWith(AndroidJUnit4.class)
public class FilesProviderTest {
    private final Context context =
            InstrumentationRegistry.getInstrumentation().getTargetContext();
    private final ContentResolver resolver = context.getContentResolver();

    private List<String> list() {
        Uri root = FilesProvider.uri("root");
        Uri children = DocumentsContract.buildChildDocumentsUri(root.getAuthority(), "root");
        List<String> ids = new ArrayList<>();
        try (Cursor cursor = resolver.query(children, null, null, null)) {
            while (cursor.moveToNext()) {
                ids.add(cursor.getString(0));
            }
        }
        return ids;
    }

    private byte[] read(Uri uri) throws Exception {
        try (InputStream in = resolver.openInputStream(uri)) {
            return in.readAllBytes();
        }
    }

    @Test
    public void aFileIsCopiedInRenamedAndDeleted() throws Exception {
        byte[] content = "a copied file".getBytes();
        Uri root = FilesProvider.uri("root");
        String type = "application/octet-stream";
        Uri uri = DocumentsContract.createDocument(resolver, root, type, "Copied.gpkg");
        assertEquals("Copied.gpkg", DocumentsContract.getDocumentId(uri));
        try (OutputStream out = resolver.openOutputStream(uri, "w")) {
            out.write(content);
        }
        // The provider gets the end of the write on another thread.
        for (int i = 0; i < 100 && !list().contains("Copied.gpkg"); i++) {
            Thread.sleep(100);
        }
        assertTrue(list().contains("Copied.gpkg"));
        assertArrayEquals(content, read(uri));

        Uri renamed = DocumentsContract.renameDocument(resolver, uri, "Renamed");
        assertEquals("Renamed.gpkg", DocumentsContract.getDocumentId(renamed));
        assertFalse(list().contains("Copied.gpkg"));
        assertArrayEquals(content, read(renamed));

        assertTrue(DocumentsContract.deleteDocument(resolver, renamed));
        assertFalse(list().contains("Renamed.gpkg"));
    }

    @Test
    public void aFileOutsideTheProjectsFolderIsNotADocument() throws Exception {
        Path secret = context.getFilesDir().toPath().resolve("secret.gpkg");
        Files.write(secret, new byte[] {1});
        Uri uri = FilesProvider.uri("../secret.gpkg");
        assertThrows(FileNotFoundException.class, () -> read(uri));
        assertThrows(FileNotFoundException.class, () -> resolver.openOutputStream(uri, "w"));
        assertArrayEquals(new byte[] {1}, Files.readAllBytes(secret));
        Files.delete(secret);
    }
}
