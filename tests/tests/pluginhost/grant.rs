use polymer_pluginhost::{
    loading::PluginRegistry,
    runtime::{PluginRuntime, PluginRuntimeOptions},
};

#[tokio::test(flavor = "current_thread")]
async fn a_granted_folder_opens_its_database_in_place_with_the_write_ahead_log() {
    let storage = tempfile::tempdir().unwrap();
    let root = storage.path().join("grant-test");
    std::fs::create_dir_all(&root).unwrap();
    std::fs::write(
        root.join("plugin.toml"),
        r#"
        [plugin]
        id = "grant-test"
        version = "1.0.0"
        class = "service"
        api = "^0.1"
        main = "plugin.js"
        "#,
    )
    .unwrap();
    std::fs::write(
        root.join("plugin.js"),
        r#"
        import { connect } from "polymer:database";
        export async function probe({ folder }) {
            const names = [];
            for await (const [name, handle] of folder.entries()) names.push(`${handle.kind}:${name}`);
            const file = await folder.getFileHandle("library.db");
            const header = new TextDecoder().decode((await (await file.getFile()).arrayBuffer()).slice(0, 15));
            const database = await connect(file);
            const rows = await database.prepare("SELECT title FROM games ORDER BY id").all();
            await database.close();
            const writable = await connect(file, { readOnly: false }).then(() => "opened", error => error.name);
            const created = await folder.getFileHandle("new.txt", { create: true }).then(() => "created", error => error.name);
            return {
                handle: folder instanceof FileSystemDirectoryHandle,
                names: names.sort(),
                header,
                titles: rows.map(row => row.title),
                writable,
                created,
            };
        }
        "#,
    )
    .unwrap();

    let library = storage.path().join("OpenEmu");
    std::fs::create_dir_all(library.join("Artwork")).unwrap();
    let database = turso::Builder::new_local(library.join("library.db").to_str().unwrap())
        .build()
        .await
        .unwrap();
    let connection = database.connect().unwrap();
    connection
        .execute_batch(
            "CREATE TABLE games (id INTEGER PRIMARY KEY, title TEXT);
             INSERT INTO games (title) VALUES ('Chrono Trigger'), ('Mother 3');",
        )
        .await
        .unwrap();
    assert!(
        std::fs::metadata(library.join("library.db-wal"))
            .unwrap()
            .len()
            > 0
    );

    let registry = PluginRegistry::new();
    registry.load(&root).unwrap();
    let runtime = PluginRuntime::new(
        registry,
        polymer_library::Directories::rooted(storage.path(), storage.path()),
        PluginRuntimeOptions::default(),
    );
    let result = runtime
        .handle()
        .invoke(
            "grant-test",
            &["probe".to_owned()],
            vec![serde_json::json!({ "folder": { "__grant": library } })],
        )
        .await
        .unwrap();
    assert_eq!(
        result,
        serde_json::json!({
            "handle": true,
            "names": ["directory:Artwork", "file:library.db", "file:library.db-wal"],
            "header": "SQLite format 3",
            "titles": ["Chrono Trigger", "Mother 3"],
            "writable": "TypeError",
            "created": "NotAllowedError",
        })
    );
    drop(connection);
}
