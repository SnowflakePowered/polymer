package gg.polymer.frontend.shell

import android.content.Intent
import android.net.Uri
import android.os.Bundle
import android.os.Environment
import android.provider.Settings
import androidx.activity.result.contract.ActivityResultContracts
import androidx.appcompat.app.AppCompatActivity

class LauncherActivity : AppCompatActivity() {
    private val storage = registerForActivityResult(ActivityResultContracts.StartActivityForResult()) {
        if (Environment.isExternalStorageManager()) openShell() else finish()
    }

    override fun onCreate(savedInstanceState: Bundle?) {
        super.onCreate(savedInstanceState)
        if (Environment.isExternalStorageManager()) {
            openShell()
        } else if (savedInstanceState == null) {
            storage.launch(Intent(Settings.ACTION_MANAGE_APP_ALL_FILES_ACCESS_PERMISSION, Uri.fromParts("package", packageName, null)))
        }
    }

    private fun openShell() {
        val shell = Intent(this, ShellActivity::class.java)
        if (intent.hasCategory(Intent.CATEGORY_HOME)) shell.addCategory(Intent.CATEGORY_HOME)
        startActivity(shell)
        finish()
    }
}
