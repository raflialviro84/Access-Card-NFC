package id.kuncinfc.app;

import android.app.NativeActivity;
import android.content.BroadcastReceiver;
import android.content.Context;
import android.content.Intent;
import android.content.IntentFilter;
import android.nfc.NfcAdapter;
import android.os.Bundle;

public final class MainActivity extends NativeActivity {
    static {
        System.loadLibrary("kuncinfc");
    }

    private final NfcStateReceiver nfcStateReceiver = new NfcStateReceiver(this);

    private static final class NfcStateReceiver extends BroadcastReceiver {
        private final MainActivity owner;

        NfcStateReceiver(MainActivity owner) {
            this.owner = owner;
        }

        @Override
        public void onReceive(Context context, Intent intent) {
            if (intent != null && NfcAdapter.ACTION_ADAPTER_STATE_CHANGED.equals(intent.getAction())) {
                int state = intent.getIntExtra(NfcAdapter.EXTRA_ADAPTER_STATE, NfcAdapter.STATE_OFF);
                boolean enabled = (state == NfcAdapter.STATE_ON);
                NfcBridge.nativeUpdateAdapterState(enabled);
                if (enabled) {
                    NfcBridge.onActivityResumed(owner);
                }
            }
        }
    }

    @Override
    protected void onCreate(Bundle savedInstanceState) {
        super.onCreate(savedInstanceState);
    }

    @Override
    protected void onResume() {
        super.onResume();
        registerReceiver(nfcStateReceiver, new IntentFilter(NfcAdapter.ACTION_ADAPTER_STATE_CHANGED));
        NfcBridge.onActivityResumed(this);
    }

    @Override
    protected void onPause() {
        NfcBridge.onActivityPaused(this);
        try {
            unregisterReceiver(nfcStateReceiver);
        } catch (IllegalArgumentException ignored) {
        }
        super.onPause();
    }
}
