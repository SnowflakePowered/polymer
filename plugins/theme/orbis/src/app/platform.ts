/** Android reports a finger as the primary mouse button, and its windows have no caption. */
export const ANDROID = window.Polymer?.sys.osIdentifier.startsWith("android-") ?? false;
