package io.github.yoshida_kd.datspin;

import android.app.NativeActivity;
import android.content.*;
import android.database.Cursor;
import android.net.Uri;
import android.os.Build;
import android.os.Bundle;
import android.os.CancellationSignal;
import android.os.ParcelFileDescriptor;
import android.print.*;
import android.provider.OpenableColumns;
import android.text.InputType;
import android.view.*;
import android.view.inputmethod.*;
import android.widget.Toast;
import java.io.*;
import java.util.Locale;

/** Files, links and the clipboard; all the rest is the program itself (libdatspin_pdf.so). Android gives no paths but
 *  addresses: a PDF is copied into the program's own folder, and what is saved goes back to its address. */
public class Main extends NativeActivity {
    static { System.loadLibrary("datspin_pdf"); }
    static native void come(String path);
    static native void here(Main me);
    /** kind: 0 words, 1 words not yet settled, 2 so many letters away, 3 the end of the line, 4 how much of the window the keyboard covers,
     *  5 and 6 files that were asked for, 7 a file that was not taken where it came from. */
    static native void typed(int kind, String words);
    private static final int OPEN = 1, SAVE = 2, PAGES = 3, SEAL = 4;
    private String waiting;

    @Override protected void onCreate(Bundle b) {
        here(this);
        super.onCreate(b);
        if (b == null) { clear(new File(getCacheDir(), "added")); take(getIntent()); }
        keys = new Keys(this);
        addContentView(keys, new ViewGroup.LayoutParams(1, 1));
        if (Build.VERSION.SDK_INT >= 30) getWindow().getDecorView().setOnApplyWindowInsetsListener((v, i) -> { typed(4, String.valueOf(i.getInsets(WindowInsets.Type.ime()).bottom)); return v.onApplyWindowInsets(i); });
        whole();
    }
    /** The system's bars lie over the window otherwise: they come when one swipes from the edge. */
    private void whole() {
        if (Build.VERSION.SDK_INT >= 30) {
            WindowInsetsController c = getWindow().getInsetsController();
            if (c == null) return;
            c.setSystemBarsBehavior(WindowInsetsController.BEHAVIOR_SHOW_TRANSIENT_BARS_BY_SWIPE);
            c.hide(WindowInsets.Type.systemBars());
        }
        else getWindow().getDecorView().setSystemUiVisibility(View.SYSTEM_UI_FLAG_IMMERSIVE_STICKY | View.SYSTEM_UI_FLAG_FULLSCREEN | View.SYSTEM_UI_FLAG_HIDE_NAVIGATION | View.SYSTEM_UI_FLAG_LAYOUT_STABLE);
    }
    @Override public void onWindowFocusChanged(boolean on) { super.onWindowFocusChanged(on); if (on) whole(); }
    private Keys keys;
    /** Nothing to be seen: where the keyboard on the screen writes to. The program shows the words itself. */
    private static class Keys extends View {
        String open = "";
        Keys(Context c) { super(c); setFocusable(true); setFocusableInTouchMode(true); }
        @Override public boolean onCheckIsTextEditor() { return true; }
        @Override public InputConnection onCreateInputConnection(EditorInfo e) {
            e.inputType = InputType.TYPE_CLASS_TEXT;
            e.imeOptions = EditorInfo.IME_ACTION_DONE | EditorInfo.IME_FLAG_NO_FULLSCREEN | EditorInfo.IME_FLAG_NO_EXTRACT_UI;
            open = "";
            return new BaseInputConnection(this, true) {
                private void clean() { open = ""; if (getEditable() != null) getEditable().clear(); }
                @Override public boolean commitText(CharSequence t, int at) { clean(); typed(0, t.toString()); return true; }
                @Override public boolean setComposingText(CharSequence t, int at) { open = t.toString(); typed(1, open); return super.setComposingText(t, at); }
                @Override public boolean finishComposingText() { String t = open; super.finishComposingText(); clean(); if (!t.isEmpty()) typed(0, t); return true; }
                @Override public boolean deleteSurroundingText(int before, int after) { if (open.isEmpty() && before > 0) typed(2, String.valueOf(Math.min(before, 1000))); return true; }
                @Override public boolean performEditorAction(int what) { finishComposingText(); typed(3, ""); return true; }
                @Override public boolean sendKeyEvent(KeyEvent k) {
                    if (k.getAction() != KeyEvent.ACTION_DOWN) return true;
                    if (k.getKeyCode() == KeyEvent.KEYCODE_DEL) typed(2, "1");
                    else if (k.getKeyCode() == KeyEvent.KEYCODE_ENTER) typed(3, "");
                    else if (k.getUnicodeChar() != 0) typed(0, new String(Character.toChars(k.getUnicodeChar())));
                    return true;
                }
            };
        }
    }
    public void keyboard(final String on) {
        runOnUiThread(() -> {
            InputMethodManager m = (InputMethodManager) getSystemService(INPUT_METHOD_SERVICE);
            if (on.isEmpty()) { m.hideSoftInputFromWindow(keys.getWindowToken(), 0); keys.clearFocus(); return; }
            keys.requestFocus();
            m.restartInput(keys);
            m.showSoftInput(keys, 0);
        });
    }
    @Override protected void onNewIntent(Intent i) { super.onNewIntent(i); take(i); }
    @Override protected void onDestroy() {
        super.onDestroy();
        // the program's loop can be made once in a process
        if (isFinishing()) System.exit(0);
    }
    private void take(Intent i) {
        if (i == null || !Intent.ACTION_VIEW.equals(i.getAction()) || i.getData() == null) return;
        fetch(i.getData(), i.getFlags());
    }
    private SharedPreferences places() { return getSharedPreferences("places", MODE_PRIVATE); }
    private String name(Uri u) {
        String n = null;
        try (Cursor c = getContentResolver().query(u, new String[] { OpenableColumns.DISPLAY_NAME }, null, null, null)) { if (c != null && c.moveToFirst()) n = c.getString(0); }
        catch (Exception e) { }
        if (n == null) n = u.getLastPathSegment();
        if (n == null) n = "PDF";
        n = n.replaceAll("[/\\\\\\x00-\\x1f]", "_");
        if (n.startsWith(".")) n = "_" + n;
        if (n.length() > 80) n = n.substring(n.length() - 80);
        return n.toLowerCase(Locale.ROOT).endsWith(".pdf") ? n : n + ".pdf";
    }
    private static void pour(InputStream in, OutputStream out) throws IOException { byte[] b = new byte[1 << 16]; for (int n; (n = in.read(b)) > 0; ) out.write(b, 0, n); }
    private static boolean same(File a, File b) throws IOException {
        if (!b.isFile() || a.length() != b.length()) return false;
        try (DataInputStream x = new DataInputStream(new FileInputStream(a)); DataInputStream y = new DataInputStream(new FileInputStream(b))) {
            byte[] p = new byte[1 << 16], q = new byte[1 << 16];
            for (long left = a.length(); left > 0; ) {
                int n = (int) Math.min(left, p.length);
                x.readFully(p, 0, n); y.readFully(q, 0, n);
                if (!java.util.Arrays.equals(p, q)) return false;
                left -= n;
            }
        }
        return true;
    }
    private void fetch(final Uri u, int flags) {
        if ((flags & Intent.FLAG_GRANT_PERSISTABLE_URI_PERMISSION) != 0) {
            try { getContentResolver().takePersistableUriPermission(u, flags & (Intent.FLAG_GRANT_READ_URI_PERMISSION | Intent.FLAG_GRANT_WRITE_URI_PERMISSION)); } catch (SecurityException e) { }
        }
        new Thread(() -> {
            try {
                // the same address has the same folder: the program remembers where one was reading
                File d = new File(getFilesDir(), "open/" + Integer.toHexString(u.toString().hashCode()));
                d.mkdirs();
                File f = new File(d, name(u)), t = new File(d, ".new");
                try (InputStream in = getContentResolver().openInputStream(u); OutputStream out = new FileOutputStream(t)) { pour(in, out); }
                String there = sum(t);
                // the last time something did not get back there: it is not to be lost
                if (f.isFile() && places().getBoolean("owed:" + f.getPath(), false) && !same(t, f)) {
                    if (there.equals(places().getString("was:" + f.getPath(), ""))) { t.delete(); give(f, u, true); come(f.getPath()); return; }
                    // it was changed there, too: both are kept, ours under another name
                    File ours = null;
                    for (int n = 1; ours == null || ours.exists(); n++) ours = new File(d, f.getName().replaceAll("(?i)\\.pdf$", "") + (ja() ? "（この端末の分" : " (of this device") + (n > 1 ? " " + n : "") + (ja() ? "）.pdf" : ").pdf"));
                    if (!f.renameTo(ours)) throw new IOException(f.getName());
                    say(ja() ? "元のファイルがほかで変わっていました。この端末で書いた分は、別のタブで開きます。" : "The file was changed elsewhere. What was written here opens in another tab.");
                    come(ours.getPath());
                }
                // unchanged: the one that is there stays, with its time; what was not saved belongs to it
                if (same(t, f)) t.delete();
                else if (!t.renameTo(f)) throw new IOException(f.getName());
                places().edit().putString(f.getPath(), u.toString()).putString("was:" + f.getPath(), there).remove("owed:" + f.getPath()).commit();
                come(f.getPath());
            } catch (Exception e) { say(e); }
        }).start();
    }
    private void say(final Object o) { runOnUiThread(() -> Toast.makeText(this, String.valueOf(o), Toast.LENGTH_LONG).show()); }
    private boolean ja() { return Locale.getDefault().getLanguage().equals("ja"); }

    // ---- called by the program (android/droid)
    public void pick(String none) {
        runOnUiThread(() -> {
            Intent i = new Intent(Intent.ACTION_OPEN_DOCUMENT).addCategory(Intent.CATEGORY_OPENABLE).setType("application/pdf");
            try { startActivityForResult(i, OPEN); } catch (ActivityNotFoundException e) { say(e.getMessage()); }
        });
    }
    /** Pages for the document, or a picture for a seal. */
    public void add(final String pages) {
        runOnUiThread(() -> {
            boolean all = !pages.isEmpty();
            Intent i = new Intent(Intent.ACTION_OPEN_DOCUMENT).addCategory(Intent.CATEGORY_OPENABLE).setType("*/*").putExtra(Intent.EXTRA_ALLOW_MULTIPLE, all)
                .putExtra(Intent.EXTRA_MIME_TYPES, all ? new String[] { "application/pdf", "image/png", "image/jpeg" } : new String[] { "image/png", "image/jpeg" });
            try { startActivityForResult(i, all ? PAGES : SEAL); } catch (ActivityNotFoundException e) { say(e.getMessage()); }
        });
    }
    private void added(final Intent i, final int kind) {
        final java.util.List<Uri> l = new java.util.ArrayList<>();
        ClipData c = i.getClipData();
        if (c != null) for (int k = 0; k < c.getItemCount(); k++) l.add(c.getItemAt(k).getUri());
        else if (i.getData() != null) l.add(i.getData());
        new Thread(() -> {
            for (Uri u : l) try {
                String t = getContentResolver().getType(u), n = name(u).replaceAll("(?i)(\\.(png|jpe?g|pdf))*$", "");
                File d = new File(getCacheDir(), "added/" + System.nanoTime());
                d.mkdirs();
                File f = new File(d, n + ("image/png".equals(t) ? ".png" : "image/jpeg".equals(t) ? ".jpg" : ".pdf"));
                try (InputStream in = getContentResolver().openInputStream(u); OutputStream out = new FileOutputStream(f)) { pour(in, out); }
                typed(kind, f.getPath());
            } catch (Exception e) { say(e); }
        }).start();
    }
    private static void clear(File f) { File[] l = f.listFiles(); if (l != null) for (File x : l) clear(x); f.delete(); }
    /** The system's screen for printing: the job's name, a new line, "-" for a copy that goes away afterwards or "+", the file. */
    public void print(final String what) {
        final int k = what.indexOf('\n');
        final String name = what.substring(0, k);
        final boolean ours = what.charAt(k + 1) == '-';
        final File f = new File(what.substring(k + 2));
        runOnUiThread(() -> ((PrintManager) getSystemService(PRINT_SERVICE)).print(name, new PrintDocumentAdapter() {
            @Override public void onLayout(PrintAttributes a, PrintAttributes b, CancellationSignal s, LayoutResultCallback r, Bundle x) {
                if (s.isCanceled()) { r.onLayoutCancelled(); return; }
                r.onLayoutFinished(new PrintDocumentInfo.Builder(name).setContentType(PrintDocumentInfo.CONTENT_TYPE_DOCUMENT).build(), false);
            }
            @Override public void onWrite(PageRange[] p, ParcelFileDescriptor to, CancellationSignal s, WriteResultCallback r) {
                new Thread(() -> {
                    try (InputStream in = new FileInputStream(f); OutputStream out = new FileOutputStream(to.getFileDescriptor())) { pour(in, out); r.onWriteFinished(new PageRange[] { PageRange.ALL_PAGES }); }
                    catch (IOException e) { r.onWriteFailed(e.getMessage()); }
                }).start();
            }
            @Override public void onFinish() { if (ours) f.delete(); }
        }, null));
    }
    public void saved(final String path) {
        final String to = places().getString(path, null);
        if (to != null) { give(new File(path), Uri.parse(to), false); return; }
        ask(path);
    }
    /** Saved by itself: nobody is asked. A file of the program's own (a note) is where it belongs already. */
    public void kept(final String path) {
        final String to = places().getString(path, null);
        if (to != null) give(new File(path), Uri.parse(to), true);
    }
    private void ask(final String path) {
        runOnUiThread(() -> {
            waiting = path;
            Intent i = new Intent(Intent.ACTION_CREATE_DOCUMENT).addCategory(Intent.CATEGORY_OPENABLE).setType("application/pdf").putExtra(Intent.EXTRA_TITLE, new File(path).getName());
            try { startActivityForResult(i, SAVE); } catch (ActivityNotFoundException e) { say(e.getMessage()); }
        });
    }
    private static String sum(File f) throws Exception {
        java.security.MessageDigest m = java.security.MessageDigest.getInstance("SHA-256");
        try (InputStream in = new FileInputStream(f)) { byte[] b = new byte[1 << 16]; for (int n; (n = in.read(b)) > 0; ) m.update(b, 0, n); }
        return new java.math.BigInteger(1, m.digest()).toString(16);
    }
    /** One after the other: two of one file must not be written at once. */
    private static final java.util.concurrent.ExecutorService GIVES = java.util.concurrent.Executors.newSingleThreadExecutor();
    private static final java.util.Set<String> WAITS = java.util.Collections.synchronizedSet(new java.util.HashSet<>());
    /** quiet: it saved itself. */
    private void give(final File f, final Uri u, final boolean quiet) {
        final String p = f.getPath();
        // until it is there: opened again, the file here is the newer one
        places().edit().putBoolean("owed:" + p, true).commit();
        // one waits already and will take the file as it is then
        if (quiet && !WAITS.add(p)) return;
        GIVES.execute(() -> {
            if (quiet) WAITS.remove(p);
            File t = new File(getCacheDir(), "give.pdf");
            try {
                // what is sent is one state of it, whatever is written meanwhile
                try (InputStream in = new FileInputStream(f); OutputStream out = new FileOutputStream(t)) { pour(in, out); }
                try (InputStream in = new FileInputStream(t); OutputStream out = getContentResolver().openOutputStream(u, "wt")) { pour(in, out); }
                SharedPreferences.Editor e = places().edit().putString(p, u.toString()).putString("was:" + p, sum(t));
                // written once more since then? that one is on its way, too
                if (!WAITS.contains(p)) e.remove("owed:" + p);
                e.commit();
            } catch (Exception e) {
                if (quiet) { typed(7, p); return; }
                // read only there (an attachment of a letter): somewhere else
                say(ja() ? "元の場所には書き込めません。保存先を選んでください。" : "It cannot be written there. Choose another place.");
                ask(p);
            }
        });
    }
    public void view(final String url) {
        if (url.endsWith("LICENSES.txt")) { licences(); return; }
        runOnUiThread(() -> { try { startActivity(new Intent(Intent.ACTION_VIEW, Uri.parse(url))); } catch (Exception e) { say(e.getMessage()); } });
    }
    private void licences() {
        runOnUiThread(() -> {
            try (InputStream in = getAssets().open("LICENSES.txt")) {
                ByteArrayOutputStream b = new ByteArrayOutputStream(); pour(in, b);
                android.widget.ListView v = new android.widget.ListView(this);
                // in pieces: one text of this length takes seconds to lay out
                v.setAdapter(new android.widget.ArrayAdapter<>(this, android.R.layout.simple_list_item_1, b.toString("UTF-8").split("\n\n+")));
                new android.app.AlertDialog.Builder(this).setView(v).setPositiveButton(android.R.string.ok, null).show();
            } catch (IOException e) { say(e.getMessage()); }
        });
    }
    public void away(String none) { runOnUiThread(() -> moveTaskToBack(true)); }
    public void copy(final String s) { runOnUiThread(() -> ((ClipboardManager) getSystemService(CLIPBOARD_SERVICE)).setPrimaryClip(ClipData.newPlainText("PDF", s))); }
    public String paste() {
        ClipData c = ((ClipboardManager) getSystemService(CLIPBOARD_SERVICE)).getPrimaryClip();
        return c == null || c.getItemCount() == 0 ? null : String.valueOf(c.getItemAt(0).coerceToText(this));
    }
    public String outbox() { return new File(getFilesDir(), "made/" + System.currentTimeMillis()).getPath(); }

    @Override protected void onActivityResult(int what, int how, Intent i) {
        super.onActivityResult(what, how, i);
        Uri u = how == RESULT_OK && i != null ? i.getData() : null;
        if (what == OPEN && u != null) fetch(u, i.getFlags());
        if ((what == PAGES || what == SEAL) && how == RESULT_OK && i != null) added(i, what == PAGES ? 5 : 6);
        if (what == SAVE) {
            if (u != null && waiting != null) {
                try { getContentResolver().takePersistableUriPermission(u, i.getFlags() & (Intent.FLAG_GRANT_READ_URI_PERMISSION | Intent.FLAG_GRANT_WRITE_URI_PERMISSION)); } catch (SecurityException e) { }
                give(new File(waiting), u, false);
            }
            else if (waiting != null) say(ja() ? "保存先が選ばれなかったので、アプリの中にだけ残っています。もう一度保存してください。" : "No place was chosen: it is kept in the app only. Save once more.");
            waiting = null;
        }
    }
}
