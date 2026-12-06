#![cfg(windows)]

use polymer_pluginhost::{
    loading::PluginRegistry,
    runtime::{PluginRuntime, PluginRuntimeOptions, ServiceEvent, ServiceEventName},
};
use std::time::Duration;
use tokio::{
    io::{AsyncBufReadExt, BufReader},
    net::windows::named_pipe::ServerOptions,
};

fn publish(handle: &polymer_pluginhost::runtime::PluginRuntimeHandle, name: &str, launch: u32) {
    handle.publish_service_event(ServiceEvent {
        name: ServiceEventName::from_launch(name).unwrap(),
        launch,
        launchable: None,
        at: 0,
        detail: serde_json::Value::Null,
    });
}

#[tokio::test(flavor = "current_thread")]
async fn a_service_plugin_receives_its_events_in_order_over_one_pipe_connection() {
    let pipe = format!("polymer-test-service-{}", std::process::id());
    let storage = tempfile::tempdir().unwrap();
    let root = storage.path().join("service");
    std::fs::create_dir_all(&root).unwrap();
    std::fs::write(
        root.join("plugin.toml"),
        format!(
            r#"
            [plugin]
            id = "service-test"
            version = "1.0.0"
            class = "service"
            api = "^0.1"
            main = "plugin.js"
            [plugin.permissions.ipc]
            pipes = ["{pipe}"]
            [service]
            events = ["launch.ready", "launch.closed"]
            "#
        ),
    )
    .unwrap();
    std::fs::write(
        root.join("plugin.js"),
        format!(
            r#"
            import {{ connect }} from "polymer:ipc";
            const encoder = new TextEncoder();
            let writer;
            export async function onEvent(event) {{
                if (!writer) {{
                    const denied = await connect("{pipe}-other").then(() => "allowed", () => "denied");
                    writer = (await connect("{pipe}")).writable.getWriter();
                    await writer.write(encoder.encode(denied + "\n"));
                }}
                await writer.write(encoder.encode(`${{event.name}}:${{event.launch}}\n`));
            }}
            "#
        ),
    )
    .unwrap();
    let server = ServerOptions::new()
        .first_pipe_instance(true)
        .max_instances(1)
        .create(format!(r"\\.\pipe\{pipe}"))
        .unwrap();

    let registry = PluginRegistry::new();
    registry.load(&root).unwrap();
    let runtime = PluginRuntime::new(
        registry,
        polymer_library::Directories::rooted(storage.path(), storage.path()),
        PluginRuntimeOptions::default(),
    );
    let handle = runtime.handle();
    publish(&handle, "ready", 7);
    publish(&handle, "achievement", 7);
    publish(&handle, "closed", 7);

    let lines = tokio::time::timeout(Duration::from_secs(30), async {
        server.connect().await.unwrap();
        let mut reader = BufReader::new(server).lines();
        let mut lines = Vec::new();
        while lines.len() < 3 {
            lines.push(reader.next_line().await.unwrap().unwrap());
        }
        lines
    })
    .await
    .unwrap();
    assert_eq!(lines, ["denied", "launch.ready:7", "launch.closed:7"]);
}
