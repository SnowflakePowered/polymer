package gg.polymer;

import android.app.Activity;
import android.content.Context;
import android.content.Intent;
import android.os.Bundle;
import android.widget.Button;
import android.widget.LinearLayout;
import android.widget.TextView;

import java.io.File;
import java.util.Map;
import java.util.concurrent.ExecutorService;
import java.util.concurrent.Executors;

/** A device harness that launches guests through the Rust platform, as a library launch will. */
public final class PolymerActivity extends Activity {
    private static final String EXTRA_PLUGIN = "gg.polymer.PLUGIN";
    private static final String EXTRA_INTENT = "gg.polymer.INTENT";
    private static final String EXTRA_GAMES = "gg.polymer.GAMES";
    private static final Map<String, Plugin> PLUGINS = Map.of(
            "ppsspp", new Plugin(null, "org.ppsspp.ppsspp", "org.ppsspp.ppsspp.PpssppActivity"),
            "dolphin", new Plugin(null, "org.dolphinemu.dolphinemu", "org.dolphinemu.dolphinemu.ui.main.MainActivity"),
            "duckstation", new Plugin("com.github.stenzek.duckstation", "com.github.stenzek.duckstation", "com.github.stenzek.duckstation.MainActivity"));

    static {
        System.loadLibrary("polymer_android_harness");
    }

    private final ExecutorService staging = Executors.newSingleThreadExecutor();
    private TextView status;

    @Override
    protected void onCreate(Bundle savedInstanceState) {
        super.onCreate(savedInstanceState);
        status = new TextView(this);
        LinearLayout root = new LinearLayout(this);
        root.setOrientation(LinearLayout.VERTICAL);
        for (String id : PLUGINS.keySet()) {
            Button launch = new Button(this);
            launch.setText(getString(R.string.launch_plugin, id));
            launch.setOnClickListener(v -> staging.execute(() -> launch(id, "{\"activity\":\"" + PLUGINS.get(id).entry + "\"}", null)));
            root.addView(launch);
        }
        root.addView(status);
        setContentView(root);
        Intent intent = getIntent();
        String id = intent.getStringExtra(EXTRA_PLUGIN);
        if (id != null) {
            String request = intent.hasExtra(EXTRA_INTENT) ? intent.getStringExtra(EXTRA_INTENT) : "{\"activity\":\"" + PLUGINS.get(id).entry + "\"}";
            staging.execute(() -> launch(id, request, intent.getStringExtra(EXTRA_GAMES)));
        }
    }

    @Override
    protected void onDestroy() {
        staging.shutdown();
        super.onDestroy();
    }

    private void launch(String id, String intent, String games) {
        try {
            Plugin plugin = PLUGINS.get(id);
            File apk = plugin.apk(this, id);
            File library = games == null ? getExternalFilesDir("games") : new File(games);
            report(launch(getApplicationContext(), getDataDir().getPath(), apk.getPath(), library.getPath(), plugin.identity, intent));
        } catch (Exception e) {
            report(e.toString());
        }
    }

    private void report(String message) {
        android.util.Log.i("polymer", message);
        runOnUiThread(() -> status.setText(message));
    }

    private static native String launch(Context context, String data, String apk, String games, String identity, String intent);

    private static final class Plugin {
        private final String installedPackage;
        private final String identity;
        private final String entry;

        private Plugin(String installedPackage, String identity, String entry) {
            this.installedPackage = installedPackage;
            this.identity = identity;
            this.entry = entry;
        }

        private File apk(Activity activity, String id) throws Exception {
            if (installedPackage != null) {
                return new File(activity.getPackageManager().getApplicationInfo(installedPackage, 0).sourceDir);
            }
            return new File(activity.getExternalFilesDir("plugins"), id + ".apk");
        }
    }
}
