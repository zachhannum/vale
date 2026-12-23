package dev.vale.app;

import android.content.ActivityNotFoundException;
import android.content.ClipData;
import android.content.Intent;
import android.net.Uri;
import android.os.Bundle;
import android.os.Process;
import android.provider.DocumentsContract;
import android.view.View;
import android.widget.Toast;

import androidx.activity.OnBackPressedCallback;
import androidx.core.graphics.Insets;
import androidx.core.view.WindowCompat;
import androidx.core.view.WindowInsetsCompat;

import com.google.androidgamesdk.GameActivity;

import java.util.ArrayList;

/**
 * Sends the window insets and the back gesture to the Rust library, and opens
 * the share sheet for it.
 */
public class MainActivity extends GameActivity {
    private static native void nativeSetInsets(int left, int top, int right, int bottom);

    private static native void nativeBack();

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

    /** Opens the share sheet with files of the projects folder. The library calls it. */
    void shareFiles(String[] names) {
        if (names.length == 0) {
            return;
        }
        ArrayList<Uri> uris = new ArrayList<>();
        for (String name : names) {
            uris.add(FilesProvider.uri(name));
        }
        boolean one = uris.size() == 1;
        Intent intent = new Intent(one ? Intent.ACTION_SEND : Intent.ACTION_SEND_MULTIPLE);
        if (one) {
            intent.putExtra(Intent.EXTRA_STREAM, uris.get(0));
            intent.setType(FilesProvider.type(names[0]));
        } else {
            intent.putParcelableArrayListExtra(Intent.EXTRA_STREAM, uris);
            intent.setType("*/*");
        }
        // The other app gets the permission for the files of the clip data.
        ClipData clip = ClipData.newRawUri(null, uris.get(0));
        for (Uri uri : uris.subList(1, uris.size())) {
            clip.addItem(new ClipData.Item(uri));
        }
        intent.setClipData(clip);
        intent.addFlags(Intent.FLAG_GRANT_READ_URI_PERMISSION);
        runOnUiThread(() -> startActivity(Intent.createChooser(intent, null)));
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
        return result;
    }
}
