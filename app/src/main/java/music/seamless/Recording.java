package music.seamless;

import java.text.Normalizer;
import java.util.Locale;

final class Recording {
    final String title, artist, album;
    final long duration;

    Recording(String title, String artist, String album, long duration) {
        this.title = title;
        this.artist = artist;
        this.album = album;
        this.duration = duration;
    }

    static String key(String text) {
        if (text == null) return "";
        return Normalizer.normalize(text, Normalizer.Form.NFKC)
                .trim().toLowerCase(Locale.ROOT).replaceAll("(?U)\\s+", " ");
    }

    boolean matches(Recording other) {
        return other != null && !key(title).isEmpty() && !key(artist).isEmpty()
                && key(title).equals(key(other.title)) && key(artist).equals(key(other.artist))
                && duration > 0 && other.duration > 0 && Math.abs(duration - other.duration) <= 2000
                && (key(album).isEmpty() || key(other.album).isEmpty() || key(album).equals(key(other.album)));
    }

    long position(long reported, long updated, long now, float speed, boolean playing) {
        if (reported < 0 || duration <= 0) return -1;
        long elapsed = playing && updated > 0 ? Math.max(0, now - updated) : 0;
        return Math.max(0, Math.min(duration, reported + (long) (elapsed * speed)));
    }
}
