package dev.vale.app;

import android.app.Activity;
import android.content.ClipData;
import android.content.Intent;
import android.net.Uri;

import androidx.core.content.FileProvider;

import java.io.File;
import java.util.ArrayList;

/** Gives files to a folder of the device or to the share sheet. */
final class Exports {
    private static final String AUTHORITY = "dev.vale.app.exports";

    private Exports() {}

    /** The user picks the place. The files have the MIME type `type`. */
    static void save(Activity activity, String[] paths, String type) {
        Intent save = new Intent(activity, SaveActivity.class);
        save.putExtra(SaveActivity.PATHS, paths);
        save.putExtra(SaveActivity.TYPE, type);
        activity.startActivity(save);
    }

    /** Shares export files with the MIME type `type`. */
    static void share(Activity activity, String[] paths, String type) {
        ArrayList<Uri> uris = new ArrayList<>();
        for (String path : paths) {
            uris.add(FileProvider.getUriForFile(activity, AUTHORITY, new File(path)));
        }
        share(activity, uris, type);
    }

    static void share(Activity activity, ArrayList<Uri> uris, String type) {
        Intent send;
        if (uris.size() == 1) {
            send = new Intent(Intent.ACTION_SEND);
            send.putExtra(Intent.EXTRA_STREAM, uris.get(0));
        } else {
            send = new Intent(Intent.ACTION_SEND_MULTIPLE);
            send.putParcelableArrayListExtra(Intent.EXTRA_STREAM, uris);
        }
        send.setType(type);
        // The other app gets the permission for the files of the clip data.
        ClipData clip = ClipData.newRawUri(null, uris.get(0));
        for (Uri uri : uris.subList(1, uris.size())) {
            clip.addItem(new ClipData.Item(uri));
        }
        send.setClipData(clip);
        send.addFlags(Intent.FLAG_GRANT_READ_URI_PERMISSION);
        activity.startActivity(Intent.createChooser(send, null));
    }
}
