//! Scans for Classic Bluetooth devices and pairs the first whose name contains
//! the given text: `cargo run -p polymer-iobluetooth --example pair -- "Pro Controller"`.

#[cfg(target_os = "macos")]
fn main() {
    use polymer_iobluetooth::SystemBluetooth;

    let target = std::env::args()
        .nth(1)
        .unwrap_or_else(|| "Pro Controller".to_owned());
    std::thread::spawn(move || {
        let runtime = tokio::runtime::Builder::new_current_thread()
            .build()
            .unwrap();
        let result = runtime.block_on(async {
            let system = SystemBluetooth::start()?;
            println!("host {} {:02x?}", system.name(), system.address());
            let devices = system.inquiry(8).await?;
            for device in &devices {
                println!(
                    "found {:02x?} {:?} cod={:06x} rssi={}",
                    device.address, device.name, device.class_of_device, device.rssi
                );
            }
            let device = devices.iter().find(|device| {
                device
                    .name
                    .as_deref()
                    .is_some_and(|name| name.contains(&target))
            });
            match device {
                Some(device) => {
                    system.pair(device.address, None).await?;
                    println!("paired {:02x?}", device.address);
                }
                None => println!("no device named {target:?}"),
            }
            Ok::<_, polymer_iobluetooth::Error>(())
        });
        if let Err(error) = result {
            eprintln!("{error}");
        }
        std::process::exit(0);
    });
    objc2_core_foundation::CFRunLoop::run();
}

#[cfg(not(target_os = "macos"))]
fn main() {}
