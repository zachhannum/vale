package dev.vale.app;

import android.app.ActivityManager;
import android.content.ActivityNotFoundException;
import android.content.ClipData;
import android.content.ClipDescription;
import android.content.ClipboardManager;
import android.content.Context;
import android.content.Intent;
import android.database.Cursor;
import android.net.Uri;
import android.os.Bundle;
import android.os.Handler;
import android.os.Looper;
import android.os.ParcelFileDescriptor;
import android.os.Process;
import android.provider.DocumentsContract;
import android.provider.OpenableColumns;
import android.view.View;
import android.widget.Toast;

import androidx.activity.OnBackPressedCallback;
import androidx.activity.result.ActivityResultLauncher;
import androidx.activity.result.contract.ActivityResultContracts;
import androidx.core.graphics.Insets;
import androidx.core.view.WindowCompat;
import androidx.core.view.WindowInsetsCompat;

import com.google.androidgamesdk.GameActivity;

import java.io.FileNotFoundException;
import java.io.IOException;
import java.util.ArrayList;

/**
 * Sends the window insets, the height of the soft keyboard, the back gesture,
 * and the reports of low memory to the Rust library. The library calls it for
 * the document picker, the share sheet, and the clipboard.
 */
public class MainActivity extends GameActivity {
    /** The time between two reads of the memory state, in milliseconds. */
    private static final long MEMORY_WAIT = 5000;

    private final Handler handler = new Handler(Looper.getMainLooper());
    private final Runnable memoryCheck = this::checkMemory;
    private boolean lowMemory;

    private final ActivityResultLauncher<String[]> picker = registerForActivityResult(
            new ActivityResultContracts.OpenDocument() {
                @Override
                public Intent createIntent(Context context, String[] types) {
                    return super.createIntent(context, types).addCategory(Intent.CATEGORY_OPENABLE);
                }
            },
            this::importDocument);

    private static native void nativeSetInsets(int left, int top, int right, int bottom);

    private static native void nativeSetKeyboard(int height);

    private static native void nativeBack();

    private static native void nativeLowMemory();

    /** Copies the picked file from `fd` before it returns. */
    private static native void nativePicked(int fd, String name, String type);

    /** The pick ended with no file. `error` is null if the user cancelled it. */
    private static native void nativePickFailed(String error);

    @Override
    protected void onCreate(Bundle savedInstanceState) {
        WindowCompat.setDecorFitsSystemWindows(getWindow(), false);
        super.onCreate(savedInstanceState);
        // The app handles each back gesture, so the gesture never closes the app.
        getOnBackPressedDispatcher().addCallback(this, new OnBackPressedCallback(true) {
            @Override
            public void handleOnBackPressed() {
                nativeBack();
            }
        });
    }

    @Override
    protected void onResume() {
        super.onResume();
        handler.post(memoryCheck);
    }

    @Override
    protected void onPause() {
        handler.removeCallbacks(memoryCheck);
        super.onPause();
    }

    @Override
    protected void onStop() {
        super.onStop();
        // The user can go to the Files app now.
        FilesProvider.notifyChange(this);
    }

    // The library does not end its event loop, and `super.onDestroy` waits for
    // that end. The app saved when it went to the background. Without this
    // call, the process stays with a blocked main thread while the Files app
    // uses the provider, and Vale cannot start again.
    @Override
    protected void onDestroy() {
        Process.killProcess(Process.myPid());
        super.onDestroy();
    }

    // Android 14 and later send no trim level to an app that shows, so the
    // activity reads the memory state.
    private void checkMemory() {
        ActivityManager.MemoryInfo info = new ActivityManager.MemoryInfo();
        getSystemService(ActivityManager.class).getMemoryInfo(info);
        if (info.lowMemory && !lowMemory) {
            nativeLowMemory();
        }
        lowMemory = info.lowMemory;
        handler.postDelayed(memoryCheck, MEMORY_WAIT);
    }

    @Override
    public void onTrimMemory(int level) {
        super.onTrimMemory(level);
        // TRIM_MEMORY_UI_HIDDEN comes each time that the app goes to the background.
        if (level >= TRIM_MEMORY_RUNNING_LOW && level != TRIM_MEMORY_UI_HIDDEN) {
            nativeLowMemory();
        }
    }

    /** Opens the document picker. The library calls it. */
    void pickFile(String[] types) {
        runOnUiThread(() -> {
            try {
                picker.launch(types);
            } catch (ActivityNotFoundException e) {
                nativePickFailed(e.toString());
            }
        });
    }

    private void importDocument(Uri uri) {
        if (uri == null) {
            nativePickFailed(null);
            return;
        }
        // A cloud service can download the file first.
        new Thread(() -> {
            try (ParcelFileDescriptor file = getContentResolver().openFileDescriptor(uri, "r")) {
                if (file == null) {
                    throw new FileNotFoundException(uri.toString());
                }
                nativePicked(file.getFd(), displayName(uri), getContentResolver().getType(uri));
            } catch (IOException | RuntimeException e) {
                nativePickFailed(e.toString());
            }
        }, "vale-import").start();
    }

    private String displayName(Uri uri) {
        String[] columns = {OpenableColumns.DISPLAY_NAME};
        try (Cursor cursor = getContentResolver().query(uri, columns, null, null, null)) {
            return cursor != null && cursor.moveToFirst() ? cursor.getString(0) : null;
        }
    }

    /** Asks for a place and saves export files there. The library calls it. */
    void saveExports(String[] paths, String type) {
        runOnUiThread(() -> Exports.save(this, paths, type));
    }

    /** Opens the share sheet with export files. The library calls it. */
    void shareExports(String[] paths, String type) {
        runOnUiThread(() -> Exports.share(this, paths, type));
    }

    /** Opens the share sheet with files of the projects folder. The library calls it. */
    void shareFiles(String[] names) {
        ArrayList<Uri> uris = new ArrayList<>();
        for (String name : names) {
            uris.add(FilesProvider.uri(name));
        }
        String type = names.length == 1 ? FilesProvider.type(names[0]) : "*/*";
        runOnUiThread(() -> Exports.share(this, uris, type));
    }

    /** The library calls the three methods of the clipboard. */
    void setClipboardText(String text) {
        clipboard().setPrimaryClip(ClipData.newPlainText("Vale", text));
    }

    String clipboardText() {
        ClipData clip = clipboard().getPrimaryClip();
        if (clip == null || clip.getItemCount() == 0) {
            return null;
        }
        CharSequence text = clip.getItemAt(0).coerceToText(this);
        return text == null ? null : text.toString();
    }

    /** This does not read the text, so Android shows no message about a read. */
    boolean hasClipboardText() {
        ClipDescription description = clipboard().getPrimaryClipDescription();
        return description != null && description.hasMimeType("text/*");
    }

    private ClipboardManager clipboard() {
        return getSystemService(ClipboardManager.class);
    }

    /**
     * Opens the projects folder in the file browser of Android. The file apps of
     * some makers do not show the location "Vale". The library calls it.
     */
    void showFiles() {
        Intent intent = new Intent(Intent.ACTION_VIEW);
        intent.setDataAndType(FilesProvider.rootUri(), DocumentsContract.Root.MIME_TYPE_ITEM);
        runOnUiThread(() -> {
            try {
                startActivity(intent);
            } catch (ActivityNotFoundException e) {
                Toast.makeText(this, "Could not open files.", Toast.LENGTH_LONG).show();
            }
        });
    }

    @Override
    public WindowInsetsCompat onApplyWindowInsets(View view, WindowInsetsCompat insets) {
        WindowInsetsCompat result = super.onApplyWindowInsets(view, insets);
        Insets safe = insets.getInsets(
                WindowInsetsCompat.Type.systemBars() | WindowInsetsCompat.Type.displayCutout());
        nativeSetInsets(safe.left, safe.top, safe.right, safe.bottom);
        nativeSetKeyboard(insets.getInsets(WindowInsetsCompat.Type.ime()).bottom);
        return result;
    }
}
