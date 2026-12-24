package dev.vale.app;

import android.os.Bundle;
import android.view.View;

import androidx.activity.OnBackPressedCallback;
import androidx.core.graphics.Insets;
import androidx.core.view.WindowCompat;
import androidx.core.view.WindowInsetsCompat;

import com.google.androidgamesdk.GameActivity;

/** Sends the window insets, the height of the soft keyboard, and the back gesture to the Rust library. */
public class MainActivity extends GameActivity {
    private static native void nativeSetInsets(int left, int top, int right, int bottom);

    private static native void nativeSetKeyboard(int height);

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
    public WindowInsetsCompat onApplyWindowInsets(View view, WindowInsetsCompat insets) {
        WindowInsetsCompat result = super.onApplyWindowInsets(view, insets);
        Insets safe = insets.getInsets(
                WindowInsetsCompat.Type.systemBars() | WindowInsetsCompat.Type.displayCutout());
        nativeSetInsets(safe.left, safe.top, safe.right, safe.bottom);
        nativeSetKeyboard(insets.getInsets(WindowInsetsCompat.Type.ime()).bottom);
        return result;
    }
}
