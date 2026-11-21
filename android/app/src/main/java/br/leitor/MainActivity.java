package br.leitor;

import android.app.NativeActivity;
import android.content.BroadcastReceiver;
import android.content.Context;
import android.content.Intent;
import android.content.IntentFilter;
import android.database.Cursor;
import android.net.Uri;
import android.os.BatteryManager;
import android.os.Bundle;
import android.os.ParcelFileDescriptor;
import android.provider.OpenableColumns;
import android.view.WindowInsets;
import android.view.WindowInsetsController;

/** Camada Java mínima: seletor de arquivos (SAF), fd para o Rust, bateria e serviço. */
public class MainActivity extends NativeActivity {
    static { System.loadLibrary("leitor"); }
    private static final int PICK = 1;

    native void nativeOnBookPicked(int fd, String uri, String name);
    native void nativeOnBattery(int level, boolean charging);

    private final BroadcastReceiver battery = new BroadcastReceiver() {
        @Override public void onReceive(Context c, Intent i) {
            int level = i.getIntExtra(BatteryManager.EXTRA_LEVEL, 100) * 100 / Math.max(1, i.getIntExtra(BatteryManager.EXTRA_SCALE, 100));
            int plugged = i.getIntExtra(BatteryManager.EXTRA_PLUGGED, 0);
            nativeOnBattery(level, plugged != 0);
        }
    };

    @Override protected void onCreate(Bundle b) {
        super.onCreate(b);
        WindowInsetsController c = getWindow().getInsetsController();
        if (c != null) {
            c.hide(WindowInsets.Type.systemBars());
            c.setSystemBarsBehavior(WindowInsetsController.BEHAVIOR_SHOW_TRANSIENT_BARS_BY_SWIPE);
        }
        registerReceiver(battery, new IntentFilter(Intent.ACTION_BATTERY_CHANGED));
        if (checkSelfPermission("android.permission.POST_NOTIFICATIONS") != 0) {
            requestPermissions(new String[]{"android.permission.POST_NOTIFICATIONS"}, 2);
        }
        handleView(getIntent());
    }

    @Override protected void onNewIntent(Intent i) {
        super.onNewIntent(i);
        setIntent(i);
        handleView(i);
    }

    private void handleView(Intent i) {
        if (i != null && Intent.ACTION_VIEW.equals(i.getAction()) && i.getData() != null) deliver(i.getData(), i.getFlags());
    }

    /** Chamado pelo Rust. */
    public void pickBook() {
        runOnUiThread(() -> {
            Intent i = new Intent(Intent.ACTION_OPEN_DOCUMENT);
            i.addCategory(Intent.CATEGORY_OPENABLE);
            i.setType("application/pdf");
            i.addFlags(Intent.FLAG_GRANT_READ_URI_PERMISSION | Intent.FLAG_GRANT_PERSISTABLE_URI_PERMISSION);
            startActivityForResult(i, PICK);
        });
    }

    @Override protected void onActivityResult(int req, int res, Intent data) {
        super.onActivityResult(req, res, data);
        if (req == PICK && res == RESULT_OK && data != null && data.getData() != null) deliver(data.getData(), data.getFlags());
    }

    private void deliver(Uri uri, int flags) {
        try {
            getContentResolver().takePersistableUriPermission(uri, Intent.FLAG_GRANT_READ_URI_PERMISSION);
        } catch (Exception e) { /* "Abrir com" pode não ser persistente */ }
        try {
            ParcelFileDescriptor p = getContentResolver().openFileDescriptor(uri, "r");
            String name = "";
            try (Cursor c = getContentResolver().query(uri, new String[]{OpenableColumns.DISPLAY_NAME}, null, null, null)) {
                if (c != null && c.moveToFirst()) name = c.getString(0);
            } catch (Exception e) { }
            nativeOnBookPicked(p.detachFd(), uri.toString(), name == null ? "" : name);
        } catch (Exception e) {
            android.util.Log.e("leitor", "abrir: " + e);
        }
    }

    /** Reabre um livro da biblioteca; devolve o fd (ou -1). */
    public int openFd(String uri) {
        try {
            return getContentResolver().openFileDescriptor(Uri.parse(uri), "r").detachFd();
        } catch (Exception e) {
            android.util.Log.e("leitor", "openFd: " + e);
            return -1;
        }
    }

    /** state: 0 parar, 1 traduzindo, 2 pausado. */
    public void service(String title, int pct, int state) {
        Intent i = new Intent(this, TranslateService.class);
        if (state == 0) { stopService(i); return; }
        i.putExtra("title", title).putExtra("pct", pct).putExtra("state", state);
        try { startForegroundService(i); } catch (Exception e) { android.util.Log.e("leitor", "service: " + e); }
    }

    public void toBack() { runOnUiThread(() -> moveTaskToBack(true)); }

    public String externalDir() {
        java.io.File f = getExternalFilesDir(null);
        return f == null ? null : f.getAbsolutePath();
    }

    /** Extras de teste (bench, add) passados com am start --es. */
    public String extra(String key) {
        Intent i = getIntent();
        return i == null ? null : i.getStringExtra(key);
    }

    @Override protected void onDestroy() {
        try { unregisterReceiver(battery); } catch (Exception e) { }
        boolean finishing = isFinishing();
        super.onDestroy();
        // O núcleo Rust não suporta recriar a activity no mesmo processo.
        if (finishing) System.exit(0);
    }
}
