package dev.stars.companion;

import android.app.job.*;
import android.content.*;
import java.util.concurrent.*;

public final class Updates extends JobService {
    private final ExecutorService io = Executors.newSingleThreadExecutor();
    private Future<?> task;
    static void schedule(Context context, boolean enabled) {
        JobScheduler scheduler = context.getSystemService(JobScheduler.class);
        if (!enabled) {
            scheduler.cancel(1);
            return;
        }
        JobInfo job = new JobInfo.Builder(1, new ComponentName(context, Updates.class))
                          .setRequiredNetworkType(JobInfo.NETWORK_TYPE_ANY)
                          .setPersisted(true)
                          .setPeriodic(900000L)
                          .build();
        if (scheduler.schedule(job) != JobScheduler.RESULT_SUCCESS)
            throw new IllegalStateException("后台更新不可用");
    }
    @Override
    public boolean onStartJob(JobParameters p) {
        task = io.submit(() -> {
            Device device = new Device(this);
            for (String host : device.hosts()) {
                if (Thread.currentThread().isInterrupted() || !device.enabled())
                    break;
                try {
                    device.request("state", host, null);
                } catch (Exception ignored) {
                }
            }
            if (!Thread.currentThread().isInterrupted())
                jobFinished(p, false);
        });
        return true;
    }
    @Override
    public boolean onStopJob(JobParameters p) {
        if (task != null)
            task.cancel(true);
        return false;
    }
    @Override
    public void onDestroy() {
        io.shutdownNow();
        super.onDestroy();
    }
}
