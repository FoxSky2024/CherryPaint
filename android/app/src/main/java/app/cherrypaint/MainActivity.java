package app.cherrypaint;

import android.app.Activity;
import android.content.ActivityNotFoundException;
import android.content.ContentResolver;
import android.content.ContentValues;
import android.content.Intent;
import android.net.Uri;
import android.os.Bundle;
import android.os.Environment;
import android.provider.MediaStore;
import android.util.Base64;
import android.util.Log;
import android.webkit.ConsoleMessage;
import android.webkit.JavascriptInterface;
import android.webkit.ValueCallback;
import android.webkit.WebChromeClient;
import android.webkit.WebResourceRequest;
import android.webkit.WebResourceResponse;
import android.webkit.WebSettings;
import android.webkit.WebView;
import android.webkit.WebViewClient;

import java.io.ByteArrayInputStream;
import java.io.IOException;
import java.io.OutputStream;
import java.util.HashMap;

/** Envoltorio de Android: muestra la interfaz incluida en el APK y guarda archivos. */
public class MainActivity extends Activity {
    // Dominio reservado para contenido local; nada sale a la red.
    private static final String HOST = "appassets.androidplatform.net";
    private static final int PICK_FILE = 1;

    private WebView web;
    private ValueCallback<Uri[]> fileCallback;

    @Override
    protected void onCreate(Bundle state) {
        super.onCreate(state);
        web = new WebView(this);
        web.setBackgroundColor(0xFF232327);
        WebSettings settings = web.getSettings();
        settings.setJavaScriptEnabled(true);
        settings.setDomStorageEnabled(true);
        settings.setAllowFileAccess(false);
        settings.setAllowContentAccess(false);
        web.addJavascriptInterface(new Saver(), "AndroidSaver");

        web.setWebViewClient(new WebViewClient() {
            @Override
            public WebResourceResponse shouldInterceptRequest(WebView view, WebResourceRequest request) {
                return asset(request.getUrl());
            }

            @Override
            public boolean shouldOverrideUrlLoading(WebView view, WebResourceRequest request) {
                // La app nunca navega fuera de su propio contenido.
                return !HOST.equals(request.getUrl().getHost());
            }
        });

        web.setWebChromeClient(new WebChromeClient() {
            @Override
            public boolean onShowFileChooser(WebView view, ValueCallback<Uri[]> callback, FileChooserParams params) {
                if (fileCallback != null) fileCallback.onReceiveValue(null);
                fileCallback = callback;
                // Android no conoce la extensión .cherry, así que se permite cualquier archivo.
                Intent intent = new Intent(Intent.ACTION_GET_CONTENT)
                        .addCategory(Intent.CATEGORY_OPENABLE)
                        .setType("*/*");
                try {
                    startActivityForResult(intent, PICK_FILE);
                } catch (ActivityNotFoundException e) {
                    fileCallback.onReceiveValue(null);
                    fileCallback = null;
                }
                return true;
            }

            @Override
            public boolean onConsoleMessage(ConsoleMessage message) {
                Log.i("CherryPaint", message.message());
                return true;
            }
        });

        setContentView(web);
        web.loadUrl("https://" + HOST + "/index.html");
    }

    private WebResourceResponse asset(Uri url) {
        if (!HOST.equals(url.getHost()) || url.getPath() == null) return notFound();
        String path = url.getPath().substring(1);
        try {
            return new WebResourceResponse(mime(path), null, getAssets().open(path));
        } catch (IOException e) {
            return notFound();
        }
    }

    private static WebResourceResponse notFound() {
        return new WebResourceResponse("text/plain", "utf-8", 404, "Not Found",
                new HashMap<>(), new ByteArrayInputStream(new byte[0]));
    }

    private static String mime(String path) {
        if (path.endsWith(".html")) return "text/html";
        if (path.endsWith(".js")) return "text/javascript";
        if (path.endsWith(".css")) return "text/css";
        if (path.endsWith(".wasm")) return "application/wasm";
        if (path.endsWith(".svg")) return "image/svg+xml";
        if (path.endsWith(".png")) return "image/png";
        return "application/octet-stream";
    }

    @Override
    protected void onActivityResult(int request, int result, Intent data) {
        if (request != PICK_FILE || fileCallback == null) return;
        Uri uri = result == RESULT_OK && data != null ? data.getData() : null;
        fileCallback.onReceiveValue(uri == null ? null : new Uri[] {uri});
        fileCallback = null;
    }

    @Override
    @SuppressWarnings("deprecation")
    public void onBackPressed() {
        // La interfaz decide: cerrar un panel, volver a la galería o salir.
        web.evaluateJavascript("Boolean(window.cherryBack && window.cherryBack())", handled -> {
            if (!"true".equals(handled)) finish();
        });
    }

    @Override
    protected void onPause() {
        // Autoguardado antes de pasar a segundo plano.
        web.evaluateJavascript("window.cherryAutosave && window.cherryAutosave()", null);
        super.onPause();
    }

    /** Recibe el archivo por partes y lo escribe en Imágenes o Descargas. */
    private class Saver {
        private Uri target;
        private OutputStream stream;

        @JavascriptInterface
        public synchronized boolean begin(String name, String type) {
            abort();
            boolean image = type.equals("image/png") || type.equals("image/jpeg");
            ContentValues values = new ContentValues();
            values.put(MediaStore.MediaColumns.DISPLAY_NAME, name);
            values.put(MediaStore.MediaColumns.MIME_TYPE, type);
            values.put(MediaStore.MediaColumns.RELATIVE_PATH,
                    (image ? Environment.DIRECTORY_PICTURES : Environment.DIRECTORY_DOWNLOADS) + "/CherryPaint");
            values.put(MediaStore.MediaColumns.IS_PENDING, 1);
            Uri collection = image
                    ? MediaStore.Images.Media.EXTERNAL_CONTENT_URI
                    : MediaStore.Downloads.EXTERNAL_CONTENT_URI;
            try {
                ContentResolver resolver = getContentResolver();
                target = resolver.insert(collection, values);
                stream = target == null ? null : resolver.openOutputStream(target);
            } catch (IOException | RuntimeException e) {
                Log.e("CherryPaint", "No se pudo crear el archivo", e);
            }
            if (stream == null) abort();
            return stream != null;
        }

        @JavascriptInterface
        public synchronized boolean append(String base64) {
            if (stream == null) return false;
            try {
                stream.write(Base64.decode(base64, Base64.DEFAULT));
                return true;
            } catch (IOException | RuntimeException e) {
                Log.e("CherryPaint", "No se pudo escribir", e);
                abort();
                return false;
            }
        }

        @JavascriptInterface
        public synchronized boolean finish() {
            if (stream == null) return false;
            try {
                stream.close();
                ContentValues values = new ContentValues();
                values.put(MediaStore.MediaColumns.IS_PENDING, 0);
                getContentResolver().update(target, values, null, null);
                stream = null;
                target = null;
                return true;
            } catch (IOException | RuntimeException e) {
                Log.e("CherryPaint", "No se pudo terminar", e);
                abort();
                return false;
            }
        }

        private void abort() {
            try {
                if (stream != null) stream.close();
            } catch (IOException ignored) {
                // El archivo incompleto se borra a continuación.
            }
            if (target != null) getContentResolver().delete(target, null, null);
            stream = null;
            target = null;
        }
    }
}
