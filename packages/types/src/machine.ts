export interface MachineFirmware {
  names: string[];
  md5: string | null;
  sha1: string | null;
  sha256: string | null;
}

export interface MachineSpec {
  id: string;
  name: string;
  kind: "console" | "handheld" | "addon" | "arcade";
  shortName: string | null;
  modelNumbers: string[];
  licensor: string | null;
  manufacturer: string | null;
  dependencies: string[];
  regions: {
    region: "northAmerica" | "europe" | "japan";
    name: string | null;
    englishName: string | null;
    shortName: string | null;
    modelNumbers: string[];
    releaseDate: string | null;
  }[];
  inputGroups: { name: string; inputs: string[]; ports: number; isAccessoryGroup: boolean }[];
  accessories: string[];
  storageDevices: {
    id: string;
    name: string;
    isRaw: boolean;
    isUserStorage: boolean;
    partitions: { id: string; name: string; isUserData: boolean }[];
  }[];
  bios: MachineFirmware[];
  sysupdates: MachineFirmware[];
}
