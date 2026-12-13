package id.kuncinfc.app;

import android.nfc.cardemulation.HostApduService;
import android.os.Bundle;

public final class KunciHostApduService extends HostApduService {
    static {
        System.loadLibrary("kuncinfc");
    }

    @Override
    public byte[] processCommandApdu(byte[] commandApdu, Bundle extras) {
        if (commandApdu == null) {
            return new byte[]{(byte) 0x6F, (byte) 0x00};
        }
        String filesDir = getFilesDir().getAbsolutePath();
        byte[] response = NfcBridge.nativeProcessCommandApdu(filesDir, commandApdu);
        if (response == null || response.length < 2) {
            return new byte[]{(byte) 0x6F, (byte) 0x00};
        }
        return response;
    }

    @Override
    public void onDeactivated(int reason) {
        NfcBridge.nativeOnHceDeactivated(reason);
    }
}
