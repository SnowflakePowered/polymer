const android = window.Polymer?.sys.osIdentifier.startsWith("android-") ?? false;

/** Whether the window has a system caption the theme draws beneath. Android windows have none. */
export const windowCaption = !android;

/** Whether text is typed on the system's on-screen keyboard instead of the theme's. */
export const systemKeyboard = android;
