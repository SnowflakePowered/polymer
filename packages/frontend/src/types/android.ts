export type ApplicationInfo = Readonly<{
  packageName: string;
  activityName: string;
  profileId: number;
  label: string;
  icon: string;
  system: boolean;
}>;

export type NotificationAction = Readonly<{
  index: number;
  title: string;
  icon: string | null;
}>;

export type NotificationInfo = Readonly<{
  title: string | null;
  text: string | null;
  subText: string | null;
  bigText: string | null;
  smallIcon: string | null;
  largeIcon: string | null;
  category: string | null;
  channelId: string | null;
  color: number;
  groupSummary: boolean;
  actions: readonly NotificationAction[];
}>;

export type StatusBarNotification = Readonly<{
  key: string;
  packageName: string;
  id: number;
  tag: string | null;
  postTime: number;
  ongoing: boolean;
  clearable: boolean;
  groupKey: string;
  notification: NotificationInfo;
}>;

type NotificationEvents = {
  listenerconnected: Event;
  listenerdisconnected: Event;
  notificationposted: CustomEvent<StatusBarNotification>;
  notificationremoved: CustomEvent<Readonly<{ key: string; reason: number }>>;
};

export interface NotificationsApi extends EventTarget {
  readonly accessGranted: boolean;
  readonly connected: boolean;
  requestAccess(): Promise<void>;
  getActiveNotifications(): Promise<readonly StatusBarNotification[]>;
  cancelNotification(key: string): Promise<void>;
  cancelAllNotifications(): Promise<void>;
  snoozeNotification(key: string, durationMs: number): Promise<void>;
  openNotification(key: string): Promise<void>;
  invokeAction(key: string, index: number): Promise<void>;
  addEventListener<K extends keyof NotificationEvents>(type: K, listener: (event: NotificationEvents[K]) => void, options?: AddEventListenerOptions | boolean): void;
  addEventListener(type: string, listener: EventListenerOrEventListenerObject | null, options?: AddEventListenerOptions | boolean): void;
}

export interface AndroidApi extends EventTarget {
  readonly applications: readonly ApplicationInfo[];
  readonly notifications: NotificationsApi;
  launchIntent(application: ApplicationInfo, intent?: string): Promise<void>;
  showAppInfo(application: ApplicationInfo): Promise<void>;
  readonly radios: Readonly<{ wifi: boolean; bluetooth: boolean }>;
  openRadioSettings(radio: "wifi" | "bluetooth"): Promise<void>;
  addEventListener(type: "backbutton", listener: (event: CustomEvent<{ held: boolean }>) => void, options?: AddEventListenerOptions | boolean): void;
  addEventListener(type: "applicationschanged" | "focus" | "blur", listener: (event: Event) => void, options?: AddEventListenerOptions | boolean): void;
  addEventListener(type: string, listener: EventListenerOrEventListenerObject | null, options?: AddEventListenerOptions | boolean): void;
}
