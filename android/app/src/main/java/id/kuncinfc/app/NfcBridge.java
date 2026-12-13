package id.kuncinfc.app;

import android.app.Activity;
import android.content.ComponentName;
import android.content.Context;
import android.content.pm.PackageManager;
import android.nfc.NfcAdapter;
import android.nfc.Tag;
import android.nfc.cardemulation.CardEmulation;
import android.os.Bundle;

import java.lang.ref.WeakReference;

public final class NfcBridge {
    static {
        System.loadLibrary("kuncinfc");
    }

    private static WeakReference<Activity> activeActivityRef = new WeakReference<>(null);
    private static volatile boolean isResumed = false;
    private static volatile int currentMode = 0;
    private static final TagReaderCallback READER_CALLBACK = new TagReaderCallback();

    private NfcBridge() {}

    private static final class TagReaderCallback implements NfcAdapter.ReaderCallback {
        @Override
        public void onTagDiscovered(Tag tag) {
            if (tag != null) {
                nativeOnTagDiscovered(tag);
            }
        }
    }

    private static final class ApplyModeTask implements Runnable {
        private final Activity activity;
        private final int mode;

        ApplyModeTask(Activity activity, int mode) {
            this.activity = activity;
            this.mode = mode;
        }

        @Override
        public void run() {
            if (isResumed) {
                applyHardwareModeOnUiThread(activity, mode);
            }
        }
    }

    public static native int nativeInit(
            String filesDir,
            boolean nfcSupported,
            boolean nfcEnabled,
            boolean hceSupported
    );

    public static native void nativeUpdateAdapterState(boolean nfcEnabled);

    public static native byte[] nativeProcessCommandApdu(String filesDir, byte[] commandApdu);

    public static native void nativeOnHceDeactivated(int reason);

    public static native void nativeOnTagDiscovered(Tag tag);

    public static void onActivityResumed(Activity activity) {
        activeActivityRef = new WeakReference<>(activity);
        isResumed = true;

        PackageManager pm = activity.getPackageManager();
        boolean hceSupported = pm.hasSystemFeature(PackageManager.FEATURE_NFC_HOST_CARD_EMULATION);
        NfcAdapter adapter = NfcAdapter.getDefaultAdapter(activity);
        boolean nfcSupported = adapter != null;
        boolean nfcEnabled = adapter != null && adapter.isEnabled();

        String filesDir = activity.getFilesDir().getAbsolutePath();
        currentMode = nativeInit(filesDir, nfcSupported, nfcEnabled, hceSupported);
        applyHardwareModeOnUiThread(activity, currentMode);
    }

    public static void onActivityPaused(Activity activity) {
        isResumed = false;
        NfcAdapter adapter = NfcAdapter.getDefaultAdapter(activity);
        if (adapter == null) {
            return;
        }
        try {
            adapter.disableReaderMode(activity);
        } catch (RuntimeException ignored) {
        }
        try {
            PackageManager pm = activity.getPackageManager();
            if (pm.hasSystemFeature(PackageManager.FEATURE_NFC_HOST_CARD_EMULATION)) {
                CardEmulation ce = CardEmulation.getInstance(adapter);
                ce.unsetPreferredService(activity);
            }
        } catch (RuntimeException ignored) {
        }
    }

    // Invoked directly from Rust over JNI when switching between HCE Listen (0) and Reader Poll (1).
    public static void applyHardwareMode(int mode) {
        currentMode = mode;
        Activity activity = activeActivityRef.get();
        if (activity == null || !isResumed) {
            return;
        }
        activity.runOnUiThread(new ApplyModeTask(activity, mode));
    }

    static void applyHardwareModeOnUiThread(Context context, int mode) {
        if (!(context instanceof Activity)) {
            return;
        }
        Activity activity = (Activity) context;
        NfcAdapter adapter = NfcAdapter.getDefaultAdapter(activity);
        if (adapter == null || !adapter.isEnabled()) {
            return;
        }

        PackageManager pm = activity.getPackageManager();
        boolean hasHce = pm.hasSystemFeature(PackageManager.FEATURE_NFC_HOST_CARD_EMULATION);

        if (mode == 1) {
            if (hasHce) {
                try {
                    CardEmulation.getInstance(adapter).unsetPreferredService(activity);
                } catch (RuntimeException ignored) {
                }
            }
            Bundle extras = new Bundle();
            // 250ms presence delay avoids interrupting multi-sector MIFARE Classic dumps.
            extras.putInt(NfcAdapter.EXTRA_READER_PRESENCE_CHECK_DELAY, 250);
            int flags = NfcAdapter.FLAG_READER_NFC_A
                    | NfcAdapter.FLAG_READER_NFC_B
                    | NfcAdapter.FLAG_READER_NFC_F
                    | NfcAdapter.FLAG_READER_NFC_V
                    | NfcAdapter.FLAG_READER_NO_PLATFORM_SOUNDS;
            adapter.enableReaderMode(activity, READER_CALLBACK, flags, extras);
        } else {
            try {
                adapter.disableReaderMode(activity);
            } catch (RuntimeException ignored) {
            }
            if (hasHce) {
                try {
                    ComponentName serviceComp = new ComponentName(activity, KunciHostApduService.class);
                    CardEmulation.getInstance(adapter).setPreferredService(activity, serviceComp);
                } catch (RuntimeException ignored) {
                }
            }
        }
    }
}
