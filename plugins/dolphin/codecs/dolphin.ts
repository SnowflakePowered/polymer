import type { FolderCodec, GameCubeSave } from "polymer:savegame";

export default {
    deletedSuffix: ".deleted",

    build({ saves }) {
        return Object.fromEntries(saves.map(save => [save.name, save.gci]));
    },

    split({ files }) {
        return {
            entries: Object.entries(files)
                .filter(([name]) => !name.includes("/") && name.toLowerCase().endsWith(".gci"))
                .map(([name, gci]) => ({ name, save: { name, gci } })),
        };
    },
} satisfies FolderCodec<GameCubeSave>;
