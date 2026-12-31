package dev.stars.companion;

import android.app.*;
import android.content.*;
import android.security.keystore.KeyGenParameterSpec;
import android.security.keystore.KeyProperties;
import android.util.Base64;
import java.io.*;
import java.net.URI;
import java.nio.charset.StandardCharsets;
import java.security.KeyStore;
import java.util.*;
import javax.crypto.*;
import javax.crypto.spec.GCMParameterSpec;
import javax.net.ssl.HttpsURLConnection;
import org.json.*;

final class Device {
    private final Context context;
    private final SharedPreferences prefs;
    private final JSONObject languages;
    private static final String KEY = "stars.companion.v1";
    private static final String TOKEN = "token:";
    private static final String CHANNEL = "stars-events";
    Device(Context c) {
        context = c.getApplicationContext();
        prefs = context.getSharedPreferences("device", Context.MODE_PRIVATE);
        languages = loadLanguages();
    }
    private JSONObject loadLanguages() {
        try (InputStream in = context.getAssets().open("native.json");
             Scanner reader = new Scanner(in, "UTF-8").useDelimiter("\\A")) {
            return new JSONObject(reader.hasNext() ? reader.next() : "{}");
        } catch (IOException | JSONException ignored) {
            return new JSONObject();
        }
    }
    private String language() {
        return prefs.getString("language", "zh-CN");
    }
    String text(String source) {
        JSONObject strings = languages.optJSONObject(language());
        return strings == null ? source : strings.optString(source, source);
    }
    String speechLanguage() {
        JSONObject strings = languages.optJSONObject(language());
        return strings == null ? "zh-CN" : strings.optString("speech", "zh-CN");
    }
    private static synchronized SecretKey key() throws Exception {
        KeyStore store = KeyStore.getInstance("AndroidKeyStore");
        store.load(null);
        if (store.containsAlias(KEY))
            return (SecretKey) store.getKey(KEY, null);
        KeyGenerator gen = KeyGenerator.getInstance(KeyProperties.KEY_ALGORITHM_AES, "AndroidKeyStore");
        gen.init(new KeyGenParameterSpec
                .Builder(KEY, KeyProperties.PURPOSE_ENCRYPT | KeyProperties.PURPOSE_DECRYPT)
                .setBlockModes(KeyProperties.BLOCK_MODE_GCM)
                .setEncryptionPaddings(KeyProperties.ENCRYPTION_PADDING_NONE)
                .setKeySize(256)
                .build());
        return gen.generateKey();
    }
    private static String encode(byte[] data) {
        return Base64.encodeToString(data, Base64.NO_WRAP);
    }
    private void store(String origin, String token) throws Exception {
        if (token.isEmpty())
            throw new IOException(text("配对返回的凭据无效"));
        Cipher c = Cipher.getInstance("AES/GCM/NoPadding");
        c.init(Cipher.ENCRYPT_MODE, key());
        c.updateAAD(origin.getBytes(StandardCharsets.UTF_8));
        String box =
            encode(c.getIV()) + ":" + encode(c.doFinal(token.getBytes(StandardCharsets.UTF_8)));
        if (!prefs.edit().putString(TOKEN + origin, box).remove("seen:" + origin).commit())
            throw new IOException(text("无法保存主机凭据"));
    }
    private String get(String origin) throws Exception {
        String[] parts = prefs.getString(TOKEN + origin, "").split(":");
        if (parts.length != 2)
            throw new IOException(text("请重新配对此主机"));
        Cipher c = Cipher.getInstance("AES/GCM/NoPadding");
        c.init(Cipher.DECRYPT_MODE, key(), new GCMParameterSpec(128, Base64.decode(parts[0], 0)));
        c.updateAAD(origin.getBytes(StandardCharsets.UTF_8));
        return new String(c.doFinal(Base64.decode(parts[1], 0)), StandardCharsets.UTF_8);
    }
    List<String> hosts() {
        List<String> list = new ArrayList<>();
        for (String k : prefs.getAll().keySet())
            if (k.startsWith(TOKEN))
                list.add(k.substring(TOKEN.length()));
        Collections.sort(list);
        return list;
    }
    boolean enabled() {
        return prefs.getBoolean("alerts", false);
    }
    void enable(boolean value) {
        SharedPreferences.Editor editor = prefs.edit().putBoolean("alerts", value);
        for (String origin : hosts()) editor.remove("seen:" + origin);
        editor.apply();
        Updates.schedule(context, value);
    }
    JSONObject request(String kind, String origin, JSONObject payload) throws Exception {
        if (kind.equals("hosts"))
            return new JSONObject().put("origins", new JSONArray(hosts()))
                .put("enabled", enabled()).put("language", language());
        if (kind.equals("language")) {
            String code = payload.getString("language");
            if (!languages.has(code))
                throw new IOException(text("不支持的请求"));
            prefs.edit().putString("language", code).apply();
            return new JSONObject().put("language", code);
        }
        URI base = new URI(origin);
        if (!"https".equals(base.getScheme()) || base.getHost() == null || base.getUserInfo() != null
            || base.getQuery() != null || base.getFragment() != null || !base.getRawPath().isEmpty())
            throw new IOException(text("请使用 HTTPS 主机根地址"));
        if (kind.equals("forget")) {
            prefs.edit().remove(TOKEN + origin).remove("seen:" + origin).commit();
            return new JSONObject();
        }
        if (!kind.equals("pair") && !kind.equals("state") && !kind.equals("action"))
            throw new IOException(text("不支持的请求"));
        HttpsURLConnection con =
            (HttpsURLConnection) base.resolve("/api/" + kind).toURL().openConnection();
        con.setInstanceFollowRedirects(false);
        con.setUseCaches(false);
        con.setConnectTimeout(10000);
        con.setReadTimeout(15000);
        try {
            if (!kind.equals("pair"))
                con.setRequestProperty("Authorization", "Bearer " + get(origin));
            con.setRequestProperty("Accept", "application/json");
            if (!kind.equals("state")) {
                con.setRequestMethod("POST");
                con.setRequestProperty("Content-Type", "application/json");
                con.setDoOutput(true);
                byte[] bytes = payload.toString().getBytes(StandardCharsets.UTF_8);
                con.setFixedLengthStreamingMode(bytes.length);
                try (OutputStream out = con.getOutputStream()) {
                    out.write(bytes);
                }
            }
            int status = con.getResponseCode();
            if (status >= 300 && status < 400)
                throw new IOException(text("主机返回重定向，已阻止"));
            ByteArrayOutputStream bytes = new ByteArrayOutputStream();
            try (InputStream stream = status >= 400 ? con.getErrorStream() : con.getInputStream()) {
                if (stream == null)
                    throw new IOException(text("请求被拒绝"));
                byte[] buffer = new byte[8192];
                int n;
                while ((n = stream.read(buffer)) != -1) {
                    if (bytes.size() + n > 4 * 1024 * 1024)
                        throw new IOException(text("响应过大"));
                    bytes.write(buffer, 0, n);
                }
            }
            JSONObject data = new JSONObject(bytes.toString("UTF-8"));
            if (status >= 400 || data.has("error") || !data.optBoolean("ok", true))
                throw new IOException(data.optString("error", text("请求被拒绝")));
            if (kind.equals("pair")) {
                store(origin, data.getString("token"));
                return new JSONObject().put("host", data.optString("host"));
            }
            if (kind.equals("state"))
                alerts(origin, data.getJSONArray("feed"));
            return data;
        } finally {
            con.disconnect();
        }
    }
    private void alerts(String origin, JSONArray feed) {
        if (!enabled())
            return;
        synchronized (Device.class) {
            String k = "seen:" + origin;
            Set<String> seen = prefs.getStringSet(k, null);
            Set<String> next = new HashSet<>();
            boolean attention = false, fresh = false;
            for (int i = 0; i < feed.length(); i++) {
                JSONObject item = feed.optJSONObject(i);
                if (item == null)
                    continue;
                String kind = item.optString("kind"), id = kind + ":" + item.optString("id");
                if (kind.equals("bot"))
                    continue;
                next.add(id);
                if (seen != null && !seen.contains(id)) {
                    fresh = true;
                    attention |= !kind.equals("done");
                }
            }
            prefs.edit().putStringSet(k, next).apply();
            if (!fresh)
                return;
            NotificationManager manager = context.getSystemService(NotificationManager.class);
            if (!manager.areNotificationsEnabled())
                return;
            manager.createNotificationChannel(
                new NotificationChannel(CHANNEL, text("任务与审批"), NotificationManager.IMPORTANCE_DEFAULT));
            Intent intent = new Intent(context, Main.class)
                                .setAction("dev.stars.FEED")
                                .addFlags(Intent.FLAG_ACTIVITY_SINGLE_TOP);
            Notification n = new Notification.Builder(context, CHANNEL)
                                 .setSmallIcon(R.drawable.star)
                                 .setContentTitle(attention ? text("Stars · 新动态") : text("Stars · 任务完成"))
                                 .setContentText(text("点按查看工作台更新"))
                                 .setAutoCancel(true)
                                 .setVisibility(Notification.VISIBILITY_PRIVATE)
                                 .setContentIntent(PendingIntent.getActivity(context, 0, intent,
                                     PendingIntent.FLAG_IMMUTABLE | PendingIntent.FLAG_UPDATE_CURRENT))
                                 .build();
            manager.notify(origin, 1, n);
        }
    }
}
