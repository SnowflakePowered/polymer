declare module "pkg:*.toml" {
    const configuration: Readonly<Record<string, any>>;
    export default configuration;
}

declare module "pkg:*" {
    const resource: import("./api.d.ts").DirEntry;
    export default resource;
}

declare module "jsr:*";
