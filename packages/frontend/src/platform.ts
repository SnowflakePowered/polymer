export const android = window.Polymer?.sys.osIdentifier.startsWith("android-") ?? false;

/** Whether the window has a system caption the theme draws beneath. Android windows have none. */
export const windowCaption = !android;

/** Whether text is typed on the system's on-screen keyboard instead of the theme's. */
export async function systemKeyboard() {
  const value = await localStorage.getItem("Polymer.systemKeyboard");
  return value === "false" || value === "off" ? false : value === "true" || value === "on" ? true : android;
}

export async function setSystemKeyboard(enabled: boolean) {
  await localStorage.setItem("Polymer.systemKeyboard", String(enabled));
}
