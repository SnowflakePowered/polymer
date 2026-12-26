package gg.polymer.frontend.login

import android.os.Bundle
import android.webkit.CookieManager
import android.webkit.WebStorage

/** A service's login page. Its cookies and storage last only while it is open, as in a private window. */
class LoginActivity : WryActivity() {
    override fun onCreate(savedInstanceState: Bundle?) {
        forget()
        super.onCreate(savedInstanceState)
    }

    override fun onDestroy() {
        super.onDestroy()
        forget()
    }

    private fun forget() {
        CookieManager.getInstance().removeAllCookies(null)
        WebStorage.getInstance().deleteAllData()
    }
}
