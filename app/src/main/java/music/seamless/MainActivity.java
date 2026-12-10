package music.seamless;

import android.app.Activity;
import android.content.ActivityNotFoundException;
import android.content.Intent;
import android.media.session.MediaController;
import android.media.session.PlaybackState;
import android.net.Uri;
import android.os.Bundle;
import android.provider.Settings;
import android.view.ViewGroup;
import android.widget.*;

import java.util.Locale;
import java.util.Map;

public final class MainActivity extends Activity {
    private LinearLayout panel;
    @Override public void onCreate(Bundle state) {
        super.onCreate(state);
        ScrollView scroll = new ScrollView(this);
        panel = new LinearLayout(this);
        panel.setOrientation(LinearLayout.VERTICAL);
        int pad = (int)(getResources().getDisplayMetrics().density * 20);
        panel.setPadding(pad, 2*pad, pad, 2*pad);
        scroll.addView(panel);
        setContentView(scroll);
    }
    @Override public void onResume() { super.onResume(); render(); }
    private void label(String text, int size) {
        TextView view = new TextView(this);
        view.setText(text);
        view.setTextSize(size);
        panel.addView(view);
    }
    private void button(String text, Runnable run) {
        Button b = new Button(this);
        b.setText(text);
        b.setAllCaps(false);
        b.setOnClickListener(v -> run.run());
        panel.addView(b, ViewGroup.LayoutParams.MATCH_PARENT, ViewGroup.LayoutParams.WRAP_CONTENT);
    }
    private void render() {
        panel.removeAllViews();
        label("Nghe tiếp", 32);
        if (!Sessions.status.isEmpty()) label(Sessions.status, 16);
        Sessions service = Sessions.connected;
        if (service == null) {
            label("Cho phép truy cập thông báo để đọc tên bài và vị trí trong phiên phát Android. Thông tin chỉ được xử lý trên máy.", 16);
            button("Mở quyền truy cập thông báo", () -> startActivity(new Intent(Settings.ACTION_NOTIFICATION_LISTENER_SETTINGS)));
        } else {
            boolean found = false;
            try {
                for (MediaController source : service.active()) {
                    Recording r = Sessions.recording(source);
                    PlaybackState s = source.getPlaybackState();
                    if (r == null || s == null || (s.getState()!=PlaybackState.STATE_PLAYING && s.getState()!=PlaybackState.STATE_PAUSED)) continue;
                    found = true;
                    long sec = Math.max(0, Sessions.position(r,s))/1000;
                    label(Sessions.APPS.get(source.getPackageName())+" · "+String.format(Locale.ROOT,"%d:%02d",sec/60,sec%60),16);
                    label(r.title+" · "+r.artist,22);
                    for (Map.Entry<String,String> target : Sessions.APPS.entrySet()) {
                        if (!target.getKey().equals(source.getPackageName()) && getPackageManager().getLaunchIntentForPackage(target.getKey()) != null)
                            button("Nghe trên "+target.getValue(), () -> open(service,source,r,target.getKey()));
                    }
                }
            } catch (SecurityException ex) { label("Quyền đọc phiên đã thay đổi.",16); }
            if (!found) label("Phát một bài trong app nguồn rồi quay lại đây.",16);
            button("Hủy chuyển", () -> {service.cancel("Đã hủy chuyển.");render();});
        }
        button("Làm mới", this::render);
    }

    private void open(Sessions service, MediaController source, Recording r, String target) {
        if (!service.begin(source,r,target)) {render();return;}
        String q=Uri.encode(r.title+" "+r.artist);
        String url;
        switch (target) {
            case "com.spotify.music": url="https://open.spotify.com/search/"+q; break;
            case "com.apple.android.music": url="https://music.apple.com/search?term="+q; break;
            case "com.aspiro.tidal": url="https://tidal.com/search?q="+q; break;
            default: url="https://music.youtube.com/search?q="+q;
        }
        try {startActivity(new Intent(Intent.ACTION_VIEW,Uri.parse(url)).setPackage(target));}
        catch (ActivityNotFoundException ex) {
            Intent launch=getPackageManager().getLaunchIntentForPackage(target);
            if (launch==null) {service.cancel("Chưa cài ứng dụng đích.");render();return;}
            try { startActivity(launch); }
            catch (ActivityNotFoundException gone) {service.cancel("Ứng dụng đích không mở được.");render();}
        }
    }
}
