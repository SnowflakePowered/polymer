package gg.polymer.frontend.system

import android.app.ActivityOptions
import android.app.Notification
import android.app.NotificationManager
import android.app.PendingIntent
import android.content.ComponentName
import android.content.Context
import android.content.Intent
import android.graphics.drawable.Icon
import android.os.Build
import android.provider.Settings
import android.service.notification.NotificationListenerService
import android.service.notification.StatusBarNotification
import org.json.JSONArray
import org.json.JSONObject

class Notifications : NotificationListenerService() {
    companion object {
        @Volatile private var listener: Notifications? = null

        fun call(app: Context, method: String, args: JSONObject): Any = when (method) {
            "accessGranted" -> checkNotNull(app.getSystemService(NotificationManager::class.java))
                .isNotificationListenerAccessGranted(ComponentName(app, Notifications::class.java))
            "connected" -> listener != null
            "requestAccess" -> app.startActivity(
                Intent(Settings.ACTION_NOTIFICATION_LISTENER_SETTINGS).addFlags(Intent.FLAG_ACTIVITY_NEW_TASK)
            )
            else -> checkNotNull(listener) { "Notification listener disconnected" }.perform(method, args)
        }
    }

    override fun onListenerConnected() {
        listener = this
        Home.emit("listenerconnected")
    }

    override fun onListenerDisconnected() {
        listener = null
        Home.emit("listenerdisconnected")
    }

    override fun onDestroy() {
        if (listener === this) onListenerDisconnected()
        super.onDestroy()
    }

    override fun onNotificationPosted(sbn: StatusBarNotification) {
        Home.emit("notificationposted", describe(sbn))
    }

    override fun onNotificationRemoved(sbn: StatusBarNotification, rankingMap: RankingMap, reason: Int) {
        Home.emit("notificationremoved", JSONObject().put("key", sbn.key).put("reason", reason))
    }

    private fun perform(method: String, args: JSONObject): Any = when (method) {
        "getActiveNotifications" -> JSONArray(activeNotifications.map(::describe))
        "cancelAllNotifications" -> cancelAllNotifications()
        "cancelNotification" -> cancelNotification(args.getString("key"))
        "snoozeNotification" -> snoozeNotification(args.getString("key"), args.getLong("durationMs").also { require(it > 0) })
        "openNotification" -> send(find(args).contentIntent)
        "invokeAction" -> send(find(args).actions?.getOrNull(args.getInt("index"))?.actionIntent)
        else -> error("Unknown notification operation")
    }

    private fun find(args: JSONObject): Notification =
        checkNotNull(getActiveNotifications(arrayOf(args.getString("key"))).firstOrNull()) {
            "Notification unavailable"
        }.notification

    private fun send(intent: PendingIntent?) {
        requireNotNull(intent) { "Notification action unavailable" }
        val options = ActivityOptions.makeBasic()
        if (Build.VERSION.SDK_INT >= 36) {
            options.pendingIntentBackgroundActivityStartMode = ActivityOptions.MODE_BACKGROUND_ACTIVITY_START_ALLOW_IF_VISIBLE
        } else if (Build.VERSION.SDK_INT >= 34) {
            options.pendingIntentBackgroundActivityStartMode = ActivityOptions.MODE_BACKGROUND_ACTIVITY_START_ALLOWED
        }
        intent.send(this, 0, null, null, null, null, options.toBundle())
    }

    private fun describe(sbn: StatusBarNotification) = JSONObject()
        .put("key", sbn.key)
        .put("packageName", sbn.packageName)
        .put("id", sbn.id)
        .put("tag", sbn.tag ?: JSONObject.NULL)
        .put("postTime", sbn.postTime)
        .put("ongoing", sbn.isOngoing)
        .put("clearable", sbn.isClearable)
        .put("groupKey", sbn.groupKey)
        .put("notification", content(sbn.notification))

    private fun icon(icon: Icon?): Any = runCatching {
        icon?.loadDrawable(this)?.let(Home::icon)
    }.getOrNull() ?: JSONObject.NULL

    private fun content(notification: Notification): JSONObject {
        val extras = notification.extras
        val actions = notification.actions.orEmpty().mapIndexed { index, action ->
            JSONObject().put("index", index).put("title", action.title.toString()).put("icon", icon(action.getIcon()))
        }
        return JSONObject()
            .put("title", extras.getCharSequence(Notification.EXTRA_TITLE)?.toString() ?: JSONObject.NULL)
            .put("text", extras.getCharSequence(Notification.EXTRA_TEXT)?.toString() ?: JSONObject.NULL)
            .put("subText", extras.getCharSequence(Notification.EXTRA_SUB_TEXT)?.toString() ?: JSONObject.NULL)
            .put("bigText", extras.getCharSequence(Notification.EXTRA_BIG_TEXT)?.toString() ?: JSONObject.NULL)
            .put("smallIcon", icon(notification.smallIcon))
            .put("largeIcon", icon(notification.getLargeIcon()))
            .put("category", notification.category ?: JSONObject.NULL)
            .put("channelId", notification.channelId ?: JSONObject.NULL)
            .put("color", notification.color)
            .put("groupSummary", notification.flags and Notification.FLAG_GROUP_SUMMARY != 0)
            .put("actions", JSONArray(actions))
    }
}
