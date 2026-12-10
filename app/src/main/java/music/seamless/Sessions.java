package music.seamless;

import android.content.ComponentName;
import android.media.MediaMetadata;
import android.media.session.MediaController;
import android.media.session.MediaSessionManager;
import android.media.session.PlaybackState;
import android.os.Handler;
import android.os.Looper;
import android.os.SystemClock;
import android.service.notification.NotificationListenerService;

import java.util.ArrayList;
import java.util.LinkedHashMap;
import java.util.List;
import java.util.Map;

public final class Sessions extends NotificationListenerService {
    static final Map<String, String> APPS = new LinkedHashMap<>();
    static {
        APPS.put("com.spotify.music", "Spotify");
        APPS.put("com.apple.android.music", "Apple Music");
        APPS.put("com.aspiro.tidal", "TIDAL");
        APPS.put("com.google.android.apps.youtube.music", "YouTube Music");
    }
    static Sessions connected;
    static String status = "";
    private final Handler handler = new Handler(Looper.getMainLooper());
    private Pending pending;
    private final Runnable check = this::check;

    private static final class Pending {
        final MediaController source;
        final Recording recording;
        final String target;
        final long deadline = SystemClock.elapsedRealtime() + 90000;
        long position;
        boolean sent;
        long sentAt;
        MediaController confirmedTarget;

        Pending(MediaController source, Recording recording, String target, long position) {
            this.source = source;
            this.recording = recording;
            this.target = target;
            this.position = position;
        }
    }

    @Override public void onListenerConnected() { connected = this; }

    @Override public void onListenerDisconnected() { disconnect(); }
    @Override public void onDestroy() { disconnect(); super.onDestroy(); }
    private void disconnect() {
        if (connected == this) connected = null;
        if (pending != null) cancel("Đã hủy vì mất quyền đọc phiên phát.");
        handler.removeCallbacks(check);
    }

    List<MediaController> active() {
        List<MediaController> result = new ArrayList<>();
        MediaSessionManager manager = getSystemService(MediaSessionManager.class);
        for (MediaController c : manager.getActiveSessions(new ComponentName(this, Sessions.class))) {
            if (APPS.containsKey(c.getPackageName())) result.add(c);
        }
        return result;
    }

    static Recording recording(MediaController c) {
        MediaMetadata m = c.getMetadata();
        if (m == null) return null;
        return new Recording(m.getString(MediaMetadata.METADATA_KEY_TITLE),
                m.getString(MediaMetadata.METADATA_KEY_ARTIST), m.getString(MediaMetadata.METADATA_KEY_ALBUM),
                m.getLong(MediaMetadata.METADATA_KEY_DURATION));
    }

    static long position(Recording r, PlaybackState s) {
        return s == null ? -1 : r.position(s.getPosition(), s.getLastPositionUpdateTime(),
                SystemClock.elapsedRealtime(), s.getPlaybackSpeed(), s.getState() == PlaybackState.STATE_PLAYING);
    }

    boolean begin(MediaController source, Recording shown, String target) {
        cancel("");
        Recording r = recording(source);
        if (r == null || !r.matches(shown)) {
            status = "Bài đã đổi hoặc thiếu tên, nghệ sĩ hay thời lượng. Hãy làm mới.";
            return false;
        }
        long pos = position(r, source.getPlaybackState());
        if (pos < 0 || pos >= r.duration) {
            status = "App nguồn chưa cung cấp vị trí có thể tiếp tục.";
            return false;
        }
        pending = new Pending(source, r, target, pos);
        status = "Đang chờ bạn chọn đúng bản thu trong " + APPS.get(target) + ".";
        handler.post(check);
        return true;
    }

    void cancel(String message) {
        pending = null;
        handler.removeCallbacks(check);
        status = message;
    }

    private void check() {
        Pending p = pending;
        if (p == null) return;
        long now = SystemClock.elapsedRealtime();
        if (now >= p.deadline) {
            cancel("Hết thời gian chờ bản thu khớp. Có thể thử lại.");
            return;
        }
        try {
            if (p.sent) {
                PlaybackState s = p.confirmedTarget.getPlaybackState();
                long pos = position(p.recording, s);
                if (p.recording.matches(recording(p.confirmedTarget)) && s != null
                        && s.getLastPositionUpdateTime() >= p.sentAt && pos >= 0
                        && Math.abs(pos - p.position) <= 2500 + (now - p.sentAt)) {
                    cancel("Đã xác nhận vị trí phát trong " + APPS.get(p.target) + ".");
                    return;
                }
                if (now - p.sentAt >= 3500) {
                    cancel("Đã gửi lệnh tua. App đích chưa xác nhận vị trí.");
                    return;
                }
            } else {
                Recording latest = recording(p.source);
                if (latest != null && !p.recording.matches(latest)) {
                    cancel("Bài nguồn đã đổi. Đã hủy chuyển.");
                    return;
                }
                PlaybackState state = p.source.getPlaybackState();
                if (state != null && (state.getState() == PlaybackState.STATE_PLAYING
                        || state.getState() == PlaybackState.STATE_PAUSED)) {
                    long pos = position(p.recording, state);
                    if (pos >= 0) p.position = pos;
                }
                for (MediaController target : active()) {
                    PlaybackState s = target.getPlaybackState();
                    if (!p.target.equals(target.getPackageName()) || s == null
                            || s.getState() != PlaybackState.STATE_PLAYING
                            || !p.recording.matches(recording(target))) continue;
                    if ((s.getActions() & PlaybackState.ACTION_SEEK_TO) == 0) {
                        cancel("App đích đang phát nhưng chưa cho tua bài này.");
                        return;
                    }
                    p.sent = true;
                    p.sentAt = now;
                    p.confirmedTarget = target;
                    p.position = Math.min(p.position, recording(target).duration - 1);
                    target.getTransportControls().seekTo(p.position);
                    break;
                }
            }
        } catch (SecurityException | IllegalStateException ex) {
            cancel("Phiên phát đã đóng hoặc quyền đã thay đổi.");
            return;
        }
        handler.postDelayed(check, 500);
    }
}
