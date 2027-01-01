package dev.stars.companion;

import android.Manifest;
import android.app.*;
import android.content.*;
import android.content.pm.PackageManager;
import android.graphics.Color;
import android.os.*;
import android.speech.RecognizerIntent;
import android.view.*;
import android.webkit.*;
import android.widget.FrameLayout;
import java.io.*;
import java.util.*;
import java.util.concurrent.*;
import org.json.*;

public final class Main extends Activity {
    private static final String BASE = "https://stars.invalid/";
    private static final String PAGE = BASE + "index.html";
    private static final int SPEECH = 1, ALERTS = 2;
    private final ExecutorService io = Executors.newFixedThreadPool(4);
    private WebView web;
    private Device device;
    private int voiceId, alertsId;

    @Override
    protected void onCreate(Bundle state) {
        super.onCreate(state);
        device = new Device(this);
        web = new WebView(this);
        web.setBackgroundColor(Color.rgb(11, 13, 20));
        WebSettings cfg = web.getSettings();
        cfg.setJavaScriptEnabled(true);
        cfg.setAllowFileAccess(false);
        cfg.setAllowContentAccess(false);
        cfg.setMixedContentMode(WebSettings.MIXED_CONTENT_NEVER_ALLOW);
        cfg.setBlockNetworkLoads(true);
        cfg.setCacheMode(WebSettings.LOAD_NO_CACHE);
        web.setWebViewClient(new WebViewClient() {
            @Override
            public boolean shouldOverrideUrlLoading(WebView w, WebResourceRequest r) {
                return true;
            }
            @Override
            public WebResourceResponse shouldInterceptRequest(WebView w, WebResourceRequest r) {
                String url = r.getUrl().toString();
                if (url.startsWith(BASE) && "GET".equals(r.getMethod())) {
                    String path = url.substring(BASE.length());
                    String mime;
                    switch (path) {
                        case "index.html":
                            mime = "text/html";
                            break;
                        case "style.css":
                            mime = "text/css";
                            break;
                        case "app.js":
                        case "i18n.js":
                            mime = "text/javascript";
                            break;
                        case "icon.svg":
                        case "flags/cn.svg":
                        case "flags/fr.svg":
                        case "flags/us.svg":
                        case "flags/jp.svg":
                        case "flags/kr.svg":
                        case "flags/de.svg":
                        case "agents/claude.svg":
                        case "agents/grok.svg":
                        case "agents/traecli.svg":
                        case "agents/pi.svg":
                        case "agents/opencode.svg":
                        case "agents/cursor-agent.svg":
                        case "agents/dsh.svg":
                            mime = "image/svg+xml";
                            break;
                        case "icon-192.png":
                        case "icon-512.png":
                        case "agents/agy.png":
                        case "agents/codex.png":
                        case "agents/kimi.png":
                        case "agents/mcode.png":
                        case "agents/zcode.png":
                        case "agents/qoder.png":
                        case "agents/gemini.png":
                        case "agents/qwen.png":
                            mime = "image/png";
                            break;
                        case "manifest.webmanifest":
                            mime = "application/manifest+json";
                            break;
                        default:
                            return denied();
                    }
                    try {
                        return new WebResourceResponse(mime, "UTF-8", getAssets().open(path));
                    } catch (IOException err) {
                        return denied();
                    }
                }
                return denied();
            }
            private WebResourceResponse denied() {
                return new WebResourceResponse("text/plain", "UTF-8", 403, "Forbidden", null,
                    new ByteArrayInputStream(new byte[0]));
            }
        });
        web.addJavascriptInterface(new Bridge(), "Stars");
        // Apply system insets outside WebView. Its HTML viewport can ignore
        // view padding and put the language selector behind the status bar.
        FrameLayout root = new FrameLayout(this);
        root.setBackgroundColor(Color.rgb(11, 13, 20));
        root.addView(web);
        if (Build.VERSION.SDK_INT >= 35)
            root.setOnApplyWindowInsetsListener((v, insets) -> {
                android.graphics.Insets edges = insets.getInsets(WindowInsets.Type.systemBars()
                    | WindowInsets.Type.displayCutout() | WindowInsets.Type.ime());
                v.setPadding(edges.left, edges.top, edges.right, edges.bottom);
                return WindowInsets.CONSUMED;
            });
        setContentView(root);
        web.loadUrl(PAGE);
    }

    private void result(int id, JSONObject data, String error) {
        runOnUiThread(() -> {
            if (web == null || !PAGE.equals(web.getUrl()))
                return;
            String encoded = JSONObject.quote(data == null ? "null" : data.toString());
            web.evaluateJavascript("window.starsResult(" + id + ",JSON.parse(" + encoded + "),"
                    + (error == null ? "null" : JSONObject.quote(error)) + ")",
                null);
        });
    }
    public final class Bridge {
        @JavascriptInterface
        public void postMessage(String raw) {
            if (raw == null || raw.length() > 65536)
                return;
            try {
                JSONObject m = new JSONObject(raw);
                final int id = m.getInt("id");
                final String kind = m.getString("kind");
                final JSONObject body = m.getJSONObject("payload");
                runOnUiThread(() -> {
                    if (web == null || !PAGE.equals(web.getUrl()))
                        return;
                    if ("alerts".equals(kind)) {
                        boolean enable = body.optBoolean("enabled");
                        if (enable && Build.VERSION.SDK_INT >= 33
                            && checkSelfPermission(Manifest.permission.POST_NOTIFICATIONS)
                                != PackageManager.PERMISSION_GRANTED) {
                            alertsId = id;
                            requestPermissions(
                                new String[] {Manifest.permission.POST_NOTIFICATIONS}, ALERTS);
                        } else
                            alerts(enable, id);
                    } else if ("voice".equals(kind)) {
                        voiceId = id;
                        try {
                            Intent intent = new Intent(RecognizerIntent.ACTION_RECOGNIZE_SPEECH)
                                                .putExtra(RecognizerIntent.EXTRA_LANGUAGE_MODEL,
                                                    RecognizerIntent.LANGUAGE_MODEL_FREE_FORM)
                                                .putExtra(RecognizerIntent.EXTRA_LANGUAGE, device.speechLanguage())
                                                .putExtra(RecognizerIntent.EXTRA_PREFER_OFFLINE, true);
                            startActivityForResult(intent, SPEECH);
                        } catch (Exception e) {
                            result(id, null, device.text("请使用系统键盘听写"));
                        }
                    } else
                        io.execute(() -> {
                            try {
                                result(id, device.request(kind, m.optString("host"), body), null);
                            } catch (Exception e) {
                                result(id, null,
                                    e instanceof IOException ? e.getMessage()
                                                             : device.text("请求失败，请检查网络与主机配对"));
                            }
                        });
                });
            } catch (JSONException ignored) {
            }
        }
    }
    private void alerts(boolean enable, int id) {
        if (enable && !getSystemService(NotificationManager.class).areNotificationsEnabled()) {
            result(id, null, device.text("请在系统设置中开启通知"));
            return;
        }
        try {
            device.enable(enable);
            result(id, new JSONObject(), null);
        } catch (Exception e) {
            result(id, null, device.text("无法设置提醒"));
        }
    }
    @Override
    public void onRequestPermissionsResult(int code, String[] permissions, int[] results) {
        super.onRequestPermissionsResult(code, permissions, results);
        if (code == ALERTS)
            alerts(true, alertsId);
    }
    @Override
    protected void onActivityResult(int code, int resultCode, Intent data) {
        super.onActivityResult(code, resultCode, data);
        if (code != SPEECH)
            return;
        ArrayList<String> texts =
            data != null ? data.getStringArrayListExtra(RecognizerIntent.EXTRA_RESULTS) : null;
        if (resultCode == RESULT_OK && texts != null && !texts.isEmpty()) {
            try {
                result(voiceId, new JSONObject().put("text", texts.get(0)), null);
            } catch (JSONException ignored) {
            }
        } else
            result(voiceId, null, device.text("未检测到语音"));
    }
    @Override
    protected void onNewIntent(Intent intent) {
        super.onNewIntent(intent);
        if ("dev.stars.FEED".equals(intent.getAction()))
            web.evaluateJavascript("window.starsFocus?.()", null);
    }
    @Override
    protected void onDestroy() {
        io.shutdownNow();
        web.removeJavascriptInterface("Stars");
        web.destroy();
        web = null;
        super.onDestroy();
    }
}
