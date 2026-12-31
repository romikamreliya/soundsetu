package spike;

import android.app.Activity;
import android.content.Intent;
import android.os.Bundle;

/** Starts the service while the app is visible. `--ez mic false` leaves out the mic type. */
public class MainActivity extends Activity {
    @Override
    protected void onCreate(Bundle b) {
        super.onCreate(b);
        startForegroundService(new Intent(this, MicService.class)
                .putExtra("mic", getIntent().getBooleanExtra("mic", true)));
    }
}
