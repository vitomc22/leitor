package br.leitor;

import android.app.Notification;
import android.app.NotificationChannel;
import android.app.NotificationManager;
import android.app.PendingIntent;
import android.app.Service;
import android.content.Intent;
import android.content.pm.ServiceInfo;
import android.os.IBinder;
import android.os.PowerManager;

/** Só mantém o processo vivo; o trabalho roda em threads Rust. */
public class TranslateService extends Service {
    private PowerManager.WakeLock lock;

    @Override public void onCreate() {
        super.onCreate();
        NotificationChannel ch = new NotificationChannel("traducao", "Tradução de livros", NotificationManager.IMPORTANCE_LOW);
        getSystemService(NotificationManager.class).createNotificationChannel(ch);
        lock = getSystemService(PowerManager.class).newWakeLock(PowerManager.PARTIAL_WAKE_LOCK, "leitor:traducao");
        lock.setReferenceCounted(false);
    }

    @Override public int onStartCommand(Intent i, int flags, int id) {
        String title = i == null ? "" : i.getStringExtra("title");
        int pct = i == null ? 0 : i.getIntExtra("pct", 0);
        int state = i == null ? 1 : i.getIntExtra("state", 1);
        String text = state == 2 ? "Pausado — bateria abaixo de 30%" : "Traduzindo " + title + " — " + pct + "%";
        PendingIntent open = PendingIntent.getActivity(this, 0, new Intent(this, MainActivity.class), PendingIntent.FLAG_IMMUTABLE);
        Notification n = new Notification.Builder(this, "traducao")
            .setSmallIcon(android.R.drawable.stat_sys_download)
            .setContentTitle("Leitor")
            .setContentText(text)
            .setProgress(100, pct, false)
            .setOngoing(true)
            .setOnlyAlertOnce(true)
            .setContentIntent(open)
            .build();
        startForeground(1, n, ServiceInfo.FOREGROUND_SERVICE_TYPE_DATA_SYNC);
        if (state == 1) lock.acquire(10 * 60 * 1000L); else if (lock.isHeld()) lock.release();
        return START_NOT_STICKY;
    }

    @Override public void onTimeout(int startId, int fgsType) {
        // Android 15: limite de 6 h/dia para dataSync.
        stopSelf();
    }

    @Override public void onDestroy() {
        if (lock != null && lock.isHeld()) lock.release();
        super.onDestroy();
    }

    @Override public IBinder onBind(Intent i) { return null; }
}
