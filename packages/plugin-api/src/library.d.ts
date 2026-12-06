export type LibraryLaunchable = Readonly<{
  id: string;
  binaryId: string;
  uri: string;
  serial: string | null;
  titleId: string | null;
  /** The game's root binary when the launchable is one of its discs. */
  parentBinaryId: string | null;
  platform: string;
  retroAchievements: Readonly<{ gameId: number; hash: string }> | null;
}>;

export type LibraryMetadata = Readonly<{
  id: string;
  parentBinaryId: string;
  key: string;
  source: string;
  producer: string;
  ordinal: number;
  data:
    | Readonly<{ kind: "scalar"; value: string | number | boolean }>
    | Readonly<{
      kind: "media"; mediaType: string; storage: "inline" | "object"; sourceUrl: string | null;
      width: number | null; height: number | null; blurhash: string | null;
    }>;
}>;

export type LibraryGame = Readonly<{
  /** The game's root binary ID. */
  id: string;
  platform: string;
  title: string;
  launchables: readonly LibraryLaunchable[];
  metadata: readonly LibraryMetadata[];
}>;

export type LibraryGameQuery = Readonly<{
  text?: string;
  platforms?: readonly string[];
  sort?: "title" | "platform" | "added";
  descending?: boolean;
  offset?: number;
  limit?: number;
  /** Only these metadata keys are returned for each game. */
  metadataKeys?: readonly string[];
}>;

/** Read access to the game library. */
export const library: Readonly<{
  games: Readonly<{
    list(query?: LibraryGameQuery): Promise<Readonly<{ games: readonly LibraryGame[]; total: number }>>;
    get(rootBinaryId: string): Promise<LibraryGame | null>;
  }>;
  launchables: Readonly<{
    get(launchableId: string): Promise<LibraryLaunchable | null>;
  }>;
}>;
