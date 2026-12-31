import type { DirectoryCodec } from "polymer:savegame";

export default {
    directories({ context: { titleId, userId }, saves }) {
        const device = "00000000000000000000000000000000";
        const base = "user/save/0000000000000000";
        return {
            [base + "/" + userId + "/" + titleId]: saves.account,
            [base + "/" + device + "/" + titleId]: saves.device,
        };
    },
} satisfies DirectoryCodec;
