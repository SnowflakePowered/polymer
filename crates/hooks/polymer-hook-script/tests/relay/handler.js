Hook.channel(7).handle(async ([value]) => {
    if (value % 2 === 0) {
        const reply = await Hook.prompt({ value });
        return new Uint8Array([reply.value]);
    }
    return new Promise((resolve, reject) => {
        Hook.thread(async () => {
            const reply = await Hook.prompt({ value });
            if (reply.cancelled) reject(new Error("cancelled"));
            else resolve(new Uint8Array([reply.value]));
        });
    });
});
