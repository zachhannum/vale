package dev.vale.app;

import android.content.ActivityNotFoundException;
import android.content.ContentResolver;
import android.net.Uri;
import android.os.Bundle;
import android.provider.DocumentsContract;
import android.util.Log;
import android.widget.Toast;

import androidx.activity.ComponentActivity;
import androidx.activity.result.ActivityResultLauncher;
import androidx.activity.result.contract.ActivityResultContracts;

import java.io.File;
import java.io.FileNotFoundException;
import java.io.IOException;
import java.io.OutputStream;
import java.nio.file.Files;

/**
 * Saves export files. One file goes to the name and the folder that the user
 * picks. Several files go to a folder. The activity has no content of its own.
 */
public class SaveActivity extends ComponentActivity {
    static final String PATHS = "paths";
    static final String TYPE = "type";

    static {
        System.loadLibrary("vale_android");
    }

    private String[] paths;
    private String type;
    private ActivityResultLauncher<String> file;
    private ActivityResultLauncher<Uri> folder;

    /** `saved`: the files are at the place that the user picked. */
    private static native void nativeEnded(boolean saved);

    private interface Copy {
        void run() throws IOException;
    }

    @Override
    protected void onCreate(Bundle savedInstanceState) {
        super.onCreate(savedInstanceState);
        paths = getIntent().getStringArrayExtra(PATHS);
        type = getIntent().getStringExtra(TYPE);
        if (paths == null || paths.length == 0 || type == null) {
            finish();
            return;
        }
        file = registerForActivityResult(
                new ActivityResultContracts.CreateDocument(type),
                uri -> save(uri, () -> copy(paths[0], uri)));
        folder = registerForActivityResult(
                new ActivityResultContracts.OpenDocumentTree(),
                uri -> save(uri, () -> copyAll(uri)));
        if (savedInstanceState != null) {
            return;
        }
        try {
            if (paths.length == 1) {
                file.launch(new File(paths[0]).getName());
            } else {
                folder.launch(null);
            }
        } catch (ActivityNotFoundException e) {
            fail(e);
            nativeEnded(false);
            finish();
        }
    }

    // The permission for the place ends with this activity, so the activity
    // stays until the copy ends.
    private void save(Uri uri, Copy copy) {
        if (uri == null) {
            nativeEnded(false);
            finish();
            return;
        }
        new Thread(() -> {
            try {
                copy.run();
                nativeEnded(true);
            } catch (IOException | RuntimeException e) {
                nativeEnded(false);
                runOnUiThread(() -> fail(e));
            }
            runOnUiThread(this::finish);
        }, "vale-save").start();
    }

    private void copyAll(Uri tree) throws IOException {
        Uri parent = DocumentsContract.buildDocumentUriUsingTree(
                tree, DocumentsContract.getTreeDocumentId(tree));
        for (String path : paths) {
            String name = new File(path).getName();
            Uri uri = DocumentsContract.createDocument(getContentResolver(), parent, type, name);
            if (uri == null) {
                throw new FileNotFoundException(name);
            }
            copy(path, uri);
        }
    }

    /** Removes the new file if the copy fails, so no part of a file stays. */
    private void copy(String path, Uri to) throws IOException {
        ContentResolver resolver = getContentResolver();
        try (OutputStream out = resolver.openOutputStream(to, "wt")) {
            if (out == null) {
                throw new FileNotFoundException(to.toString());
            }
            Files.copy(new File(path).toPath(), out);
        } catch (IOException | RuntimeException e) {
            try {
                DocumentsContract.deleteDocument(resolver, to);
            } catch (FileNotFoundException | RuntimeException ignored) {
                // The place does not permit a removal.
            }
            throw e;
        }
    }

    private void fail(Exception e) {
        Log.e("Vale", "The save of an export failed", e);
        Toast.makeText(getApplicationContext(), "Could not save file.", Toast.LENGTH_LONG).show();
    }
}
