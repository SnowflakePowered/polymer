export const android = window.Polymer?.sys.osIdentifier.startsWith("android-") ?? false;
export const macos = window.Polymer?.sys.osIdentifier.startsWith("macos-") ?? false;

export const windowCaption = !android;

export const platformName = (platform: string) => window.Polymer.machine(platform)?.name ?? platform;

export const platformShortName = (platform: string) => {
  const machine = window.Polymer.machine(platform);
  return machine?.shortName ?? machine?.name ?? platform;
};

export async function systemKeyboard() {
  const value = await localStorage.getItem("Polymer.systemKeyboard");
  return value === "false" || value === "off" ? false : value === "true" || value === "on" ? true : android;
}

export async function setSystemKeyboard(enabled: boolean) {
  await localStorage.setItem("Polymer.systemKeyboard", String(enabled));
}
