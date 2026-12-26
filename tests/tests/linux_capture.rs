#![cfg(target_os = "linux")]

use ash::{khr, vk};
use polymer_consumer_vulkan::{ImportedImageRing, ProducerTimeline, physical_device_matches};
use polymer_ipc::input::host::InputIpcListener;
use polymer_ipc::{FdResources, LocalSocket, LocalSocketListener, Message, StreamReady};
use polymer_platform::{GraphicsHook, Guest, GuestLaunchRequest, Hooks};
use polymer_platform_linux::GuestPlatform;
use polymer_protocol::{
    ConsumerApi, ExternalImageKind, FrameReady, Handshake, PROTOCOL_VERSION, RenderConfiguration,
    SurfaceRequest,
};
use polymer_vfs::{
    FilesystemHost, FilesystemPlan, HostFileFactory, MountedFilesystem, Permissions, Resource,
    ResourceOrigin,
};
use polymer_vfs_fuse::FuseFilesystemHost;
use std::{ffi::OsString, path::PathBuf, sync::Arc, time::Duration};
use x11rb::{
    connection::Connection,
    protocol::xproto::{ConnectionExt, CreateWindowAux, WindowClass},
    xcb_ffi::XCBConnection,
};

const GUEST: &str = "POLYMER_CAPTURE_GUEST";
const TEST: &str = "vulkan_guests_present_into_shared_images";
const WIDTH: u32 = 64;
const HEIGHT: u32 = 48;
/// Linear B8G8R8A8 bytes of the colour the guest clears to.
const CLEARED: [u8; 4] = [191, 128, 64, 255];
const FRAMES: usize = 8;

/// A minimal Vulkan application: an XCB window whose swapchain it clears.
struct GuestApplication {
    _entry: ash::Entry,
    device: ash::Device,
    swapchains: khr::swapchain::Device,
    swapchain: vk::SwapchainKHR,
    images: Vec<vk::Image>,
    queue: vk::Queue,
    command: vk::CommandBuffer,
    acquired: vk::Semaphore,
    rendered: vk::Semaphore,
    fence: vk::Fence,
}

impl GuestApplication {
    fn start() -> Self {
        let (connection, screen) = XCBConnection::connect(None).unwrap();
        let root = connection.setup().roots[screen].root;
        let window = connection.generate_id().unwrap();
        connection
            .create_window(
                x11rb::COPY_DEPTH_FROM_PARENT,
                window,
                root,
                0,
                0,
                WIDTH as u16,
                HEIGHT as u16,
                0,
                WindowClass::INPUT_OUTPUT,
                0,
                &CreateWindowAux::new(),
            )
            .unwrap();
        connection.map_window(window).unwrap();
        connection.flush().unwrap();
        let entry = unsafe { ash::Entry::load() }.unwrap();
        let application = vk::ApplicationInfo::default().api_version(vk::API_VERSION_1_3);
        let extensions = [khr::surface::NAME.as_ptr(), khr::xcb_surface::NAME.as_ptr()];
        let instance = unsafe {
            entry.create_instance(
                &vk::InstanceCreateInfo::default()
                    .application_info(&application)
                    .enabled_extension_names(&extensions),
                None,
            )
        }
        .unwrap();
        let surface = unsafe {
            khr::xcb_surface::Instance::new(&entry, &instance).create_xcb_surface(
                &vk::XcbSurfaceCreateInfoKHR::default()
                    .connection(connection.get_raw_xcb_connection())
                    .window(window),
                None,
            )
        }
        .unwrap();
        std::mem::forget(connection);
        let physical_device = unsafe { instance.enumerate_physical_devices() }.unwrap()[0];
        let priorities = [1.0];
        let queues = [vk::DeviceQueueCreateInfo::default()
            .queue_family_index(0)
            .queue_priorities(&priorities)];
        let extensions = [khr::swapchain::NAME.as_ptr()];
        let device = unsafe {
            instance.create_device(
                physical_device,
                &vk::DeviceCreateInfo::default()
                    .queue_create_infos(&queues)
                    .enabled_extension_names(&extensions),
                None,
            )
        }
        .unwrap();
        let swapchains = khr::swapchain::Device::new(&instance, &device);
        let swapchain = unsafe {
            swapchains.create_swapchain(
                &vk::SwapchainCreateInfoKHR::default()
                    .surface(surface)
                    .min_image_count(3)
                    .image_format(vk::Format::B8G8R8A8_UNORM)
                    .image_color_space(vk::ColorSpaceKHR::SRGB_NONLINEAR)
                    .image_extent(vk::Extent2D {
                        width: WIDTH,
                        height: HEIGHT,
                    })
                    .image_array_layers(1)
                    .image_usage(vk::ImageUsageFlags::TRANSFER_DST)
                    .pre_transform(vk::SurfaceTransformFlagsKHR::IDENTITY)
                    .composite_alpha(vk::CompositeAlphaFlagsKHR::OPAQUE)
                    .present_mode(vk::PresentModeKHR::FIFO)
                    .clipped(true),
                None,
            )
        }
        .unwrap();
        let images = unsafe { swapchains.get_swapchain_images(swapchain) }.unwrap();
        let pool = unsafe {
            device.create_command_pool(
                &vk::CommandPoolCreateInfo::default()
                    .flags(vk::CommandPoolCreateFlags::RESET_COMMAND_BUFFER),
                None,
            )
        }
        .unwrap();
        let command = unsafe {
            device.allocate_command_buffers(
                &vk::CommandBufferAllocateInfo::default()
                    .command_pool(pool)
                    .command_buffer_count(1),
            )
        }
        .unwrap()[0];
        let semaphore = || {
            unsafe { device.create_semaphore(&vk::SemaphoreCreateInfo::default(), None) }.unwrap()
        };
        Self {
            _entry: entry,
            queue: unsafe { device.get_device_queue(0, 0) },
            acquired: semaphore(),
            rendered: semaphore(),
            fence: unsafe { device.create_fence(&vk::FenceCreateInfo::default(), None) }.unwrap(),
            device,
            swapchains,
            swapchain,
            images,
            command,
        }
    }

    fn barrier(&self, image: vk::Image, from: vk::ImageLayout, to: vk::ImageLayout) {
        let barrier = vk::ImageMemoryBarrier::default()
            .image(image)
            .old_layout(from)
            .new_layout(to)
            .src_access_mask(vk::AccessFlags::TRANSFER_WRITE)
            .dst_access_mask(vk::AccessFlags::TRANSFER_WRITE)
            .src_queue_family_index(vk::QUEUE_FAMILY_IGNORED)
            .dst_queue_family_index(vk::QUEUE_FAMILY_IGNORED)
            .subresource_range(Self::color());
        unsafe {
            self.device.cmd_pipeline_barrier(
                self.command,
                vk::PipelineStageFlags::TRANSFER,
                vk::PipelineStageFlags::TRANSFER,
                vk::DependencyFlags::empty(),
                &[],
                &[],
                &[barrier],
            );
        }
    }

    fn color() -> vk::ImageSubresourceRange {
        vk::ImageSubresourceRange::default()
            .aspect_mask(vk::ImageAspectFlags::COLOR)
            .level_count(1)
            .layer_count(1)
    }

    fn present(&self) -> Result<(), vk::Result> {
        let (index, _) = unsafe {
            self.swapchains.acquire_next_image(
                self.swapchain,
                Duration::from_secs(5).as_nanos() as u64,
                self.acquired,
                vk::Fence::null(),
            )?
        };
        let image = self.images[index as usize];
        unsafe {
            self.device
                .begin_command_buffer(self.command, &vk::CommandBufferBeginInfo::default())?;
        }
        self.barrier(
            image,
            vk::ImageLayout::UNDEFINED,
            vk::ImageLayout::TRANSFER_DST_OPTIMAL,
        );
        unsafe {
            self.device.cmd_clear_color_image(
                self.command,
                image,
                vk::ImageLayout::TRANSFER_DST_OPTIMAL,
                &vk::ClearColorValue {
                    float32: [0.25, 0.5, 0.75, 1.0],
                },
                &[Self::color()],
            );
        }
        self.barrier(
            image,
            vk::ImageLayout::TRANSFER_DST_OPTIMAL,
            vk::ImageLayout::PRESENT_SRC_KHR,
        );
        let waits = [self.acquired];
        let stages = [vk::PipelineStageFlags::TRANSFER];
        let commands = [self.command];
        let signals = [self.rendered];
        let swapchains = [self.swapchain];
        let indices = [index];
        unsafe {
            self.device.end_command_buffer(self.command)?;
            self.device.queue_submit(
                self.queue,
                &[vk::SubmitInfo::default()
                    .wait_semaphores(&waits)
                    .wait_dst_stage_mask(&stages)
                    .command_buffers(&commands)
                    .signal_semaphores(&signals)],
                self.fence,
            )?;
            self.swapchains.queue_present(
                self.queue,
                &vk::PresentInfoKHR::default()
                    .wait_semaphores(&signals)
                    .swapchains(&swapchains)
                    .image_indices(&indices),
            )?;
            self.device.wait_for_fences(&[self.fence], true, u64::MAX)?;
            self.device.reset_fences(&[self.fence])
        }
    }
}

/// Reads imported slots back on a device of the viewer's own.
struct Viewer {
    _entry: ash::Entry,
    instance: ash::Instance,
    device: ash::Device,
    physical_device: vk::PhysicalDevice,
    queue: vk::Queue,
    command: vk::CommandBuffer,
    buffer: vk::Buffer,
    memory: vk::DeviceMemory,
    extent: vk::Extent2D,
}

impl Viewer {
    fn new(stream: &StreamReady) -> Self {
        let entry = unsafe { ash::Entry::load() }.unwrap();
        let application = vk::ApplicationInfo::default().api_version(vk::API_VERSION_1_3);
        let instance = unsafe {
            entry.create_instance(
                &vk::InstanceCreateInfo::default().application_info(&application),
                None,
            )
        }
        .unwrap();
        let physical_device = unsafe { instance.enumerate_physical_devices() }
            .unwrap()
            .into_iter()
            .find(|&device| physical_device_matches(&instance, device, stream))
            .expect("the viewer shares the guest's GPU");
        let priorities = [1.0];
        let queues = [vk::DeviceQueueCreateInfo::default()
            .queue_family_index(0)
            .queue_priorities(&priorities)];
        let extensions = [
            khr::external_memory_fd::NAME.as_ptr(),
            ash::ext::external_memory_dma_buf::NAME.as_ptr(),
            ash::ext::image_drm_format_modifier::NAME.as_ptr(),
            khr::external_semaphore_fd::NAME.as_ptr(),
            ash::ext::queue_family_foreign::NAME.as_ptr(),
        ];
        let mut features = vk::PhysicalDeviceVulkan12Features::default().timeline_semaphore(true);
        let device = unsafe {
            instance.create_device(
                physical_device,
                &vk::DeviceCreateInfo::default()
                    .push_next(&mut features)
                    .queue_create_infos(&queues)
                    .enabled_extension_names(&extensions),
                None,
            )
        }
        .unwrap();
        let buffer = unsafe {
            device.create_buffer(
                &vk::BufferCreateInfo::default()
                    .size(u64::from(stream.width * stream.height * 4))
                    .usage(vk::BufferUsageFlags::TRANSFER_DST),
                None,
            )
        }
        .unwrap();
        let requirements = unsafe { device.get_buffer_memory_requirements(buffer) };
        let properties = unsafe { instance.get_physical_device_memory_properties(physical_device) };
        let host = properties.memory_types[..properties.memory_type_count as usize]
            .iter()
            .enumerate()
            .position(|(index, ty)| {
                requirements.memory_type_bits & (1 << index) != 0
                    && ty.property_flags.contains(
                        vk::MemoryPropertyFlags::HOST_VISIBLE
                            | vk::MemoryPropertyFlags::HOST_COHERENT,
                    )
            })
            .unwrap() as u32;
        let memory = unsafe {
            device.allocate_memory(
                &vk::MemoryAllocateInfo::default()
                    .allocation_size(requirements.size)
                    .memory_type_index(host),
                None,
            )
        }
        .unwrap();
        unsafe { device.bind_buffer_memory(buffer, memory, 0) }.unwrap();
        let pool = unsafe {
            device.create_command_pool(
                &vk::CommandPoolCreateInfo::default()
                    .flags(vk::CommandPoolCreateFlags::RESET_COMMAND_BUFFER),
                None,
            )
        }
        .unwrap();
        let command = unsafe {
            device.allocate_command_buffers(
                &vk::CommandBufferAllocateInfo::default()
                    .command_pool(pool)
                    .command_buffer_count(1),
            )
        }
        .unwrap()[0];
        Self {
            queue: unsafe { device.get_device_queue(0, 0) },
            _entry: entry,
            instance,
            device,
            physical_device,
            command,
            buffer,
            memory,
            extent: vk::Extent2D {
                width: stream.width,
                height: stream.height,
            },
        }
    }

    fn import(&self, stream: &StreamReady, resources: &FdResources) -> ImportedImageRing {
        ImportedImageRing::import_into(
            &self.instance,
            self.device.clone(),
            self.physical_device,
            stream,
            resources,
        )
        .unwrap()
    }

    fn ownership(
        image: vk::Image,
        layouts: (vk::ImageLayout, vk::ImageLayout),
        families: (u32, u32),
    ) -> vk::ImageMemoryBarrier<'static> {
        vk::ImageMemoryBarrier::default()
            .image(image)
            .old_layout(layouts.0)
            .new_layout(layouts.1)
            .src_queue_family_index(families.0)
            .dst_queue_family_index(families.1)
            .src_access_mask(vk::AccessFlags::MEMORY_WRITE)
            .dst_access_mask(vk::AccessFlags::TRANSFER_READ)
            .subresource_range(GuestApplication::color())
    }

    fn barrier(&self, barrier: vk::ImageMemoryBarrier<'_>) {
        unsafe {
            self.device.cmd_pipeline_barrier(
                self.command,
                vk::PipelineStageFlags::ALL_COMMANDS,
                vk::PipelineStageFlags::ALL_COMMANDS,
                vk::DependencyFlags::empty(),
                &[],
                &[],
                &[barrier],
            );
        }
    }

    /// Takes the slot from the producer, copies it out, and hands it back.
    fn read(&self, image: vk::Image) -> Vec<u8> {
        let copy = vk::BufferImageCopy::default()
            .image_subresource(
                vk::ImageSubresourceLayers::default()
                    .aspect_mask(vk::ImageAspectFlags::COLOR)
                    .layer_count(1),
            )
            .image_extent(vk::Extent3D {
                width: self.extent.width,
                height: self.extent.height,
                depth: 1,
            });
        let commands = [self.command];
        let device = &self.device;
        unsafe {
            device
                .begin_command_buffer(self.command, &vk::CommandBufferBeginInfo::default())
                .unwrap();
        }
        self.barrier(Self::ownership(
            image,
            (
                vk::ImageLayout::GENERAL,
                vk::ImageLayout::TRANSFER_SRC_OPTIMAL,
            ),
            (vk::QUEUE_FAMILY_FOREIGN_EXT, 0),
        ));
        unsafe {
            device.cmd_copy_image_to_buffer(
                self.command,
                image,
                vk::ImageLayout::TRANSFER_SRC_OPTIMAL,
                self.buffer,
                &[copy],
            );
        }
        self.barrier(Self::ownership(
            image,
            (
                vk::ImageLayout::TRANSFER_SRC_OPTIMAL,
                vk::ImageLayout::GENERAL,
            ),
            (0, vk::QUEUE_FAMILY_FOREIGN_EXT),
        ));
        unsafe {
            device.end_command_buffer(self.command).unwrap();
            device
                .queue_submit(
                    self.queue,
                    &[vk::SubmitInfo::default().command_buffers(&commands)],
                    vk::Fence::null(),
                )
                .unwrap();
            device.queue_wait_idle(self.queue).unwrap();
            let mapped = device
                .map_memory(self.memory, 0, vk::WHOLE_SIZE, vk::MemoryMapFlags::empty())
                .unwrap();
            let pixels = std::slice::from_raw_parts(
                mapped.cast::<u8>(),
                (self.extent.width * self.extent.height * 4) as usize,
            )
            .to_vec();
            device.unmap_memory(self.memory);
            pixels
        }
    }
}

fn artifacts() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("../target/debug")
        .canonicalize()
        .unwrap()
}

/// Launches this test executable as the guest, through a FUSE mount.
/// A program to run as the guest, and the hook that captures it.
struct Program {
    path: PathBuf,
    arguments: Vec<String>,
    environment: Vec<(OsString, OsString)>,
    hook: GraphicsHook,
}

fn launch(session: &str, program: Program) -> (MountedFilesystem, Box<dyn Guest>) {
    let host = FuseFilesystemHost;
    assert!(host.supported(), "/dev/fuse is unavailable");
    let mut plan = FilesystemPlan::default();
    plan.mount_file(
        "/guest".parse().unwrap(),
        Arc::new(Resource::new(
            Arc::new(HostFileFactory::new(program.path, false)),
            "rx".parse::<Permissions>().unwrap(),
            ResourceOrigin::HostFile,
        )),
        "rx".parse().unwrap(),
    );
    let filesystem = host
        .mount(host.allocate_endpoint(), Arc::new(plan.seal().unwrap()))
        .unwrap();
    let request = GuestLaunchRequest {
        session: session.to_owned(),
        executable: "/guest".parse().unwrap(),
        arguments: program.arguments,
        environment: program.environment,
        working_directory: None,
        artifact_root: artifacts(),
        hooks: Hooks {
            graphics: vec![program.hook],
            input: Vec::new(),
            scripts: Vec::new(),
        },
        isolate: true,
        render_configuration: RenderConfiguration {
            surfaces: vec![SurfaceRequest {
                index: 0,
                pattern: None,
                rotation: 0,
            }],
        },
        intent: None,
        paid: false,
    };
    let guest = GuestPlatform::launch(
        &request,
        &filesystem,
        InputIpcListener::bind(session).unwrap(),
    )
    .unwrap();
    (filesystem, guest)
}

fn announce(control: &mut LocalSocket) -> StreamReady {
    control
        .send(Message::Hello(Handshake {
            protocol_version: PROTOCOL_VERSION,
            process_id: std::process::id(),
            preferred_consumer: ConsumerApi::Vulkan,
        }))
        .unwrap();
    loop {
        if let Message::StreamReady(stream) = control.receive().unwrap() {
            return stream;
        }
    }
}

/// Launches `program`, accepts its stream, and checks `FRAMES` of its frames.
fn receive(program: Program, check: impl Fn(&StreamReady, &[u8])) {
    let session = format!(
        "polymer-capture-test-{}-{:?}",
        std::process::id(),
        program.hook
    );
    let listener = LocalSocketListener::bind(&session).unwrap();
    let (_filesystem, mut guest) = launch(&session, program);
    let mut control = listener.accept().unwrap();
    control
        .set_read_timeout(Some(Duration::from_secs(20)))
        .unwrap();
    let stream = announce(&mut control);
    assert_eq!(stream.image_kind, ExternalImageKind::DmaBuf);
    let resources = control.take_stream_resources().unwrap();
    let timeline = ProducerTimeline::open(&stream, &resources).unwrap();
    let viewer = Viewer::new(&stream);
    let ring = viewer.import(&stream, &resources);
    control.send(Message::StreamAccepted).unwrap();
    let mut observed = 0;
    for _ in 0..FRAMES {
        observed = timeline.wait_beyond(observed).unwrap();
        let frame = FrameReady::observed(observed);
        check(&stream, &viewer.read(ring.image(frame.slot).unwrap()));
        let release = [ring.release_semaphore().unwrap()];
        unsafe {
            viewer.device.queue_submit(
                viewer.queue,
                &[vk::SubmitInfo::default().signal_semaphores(&release)],
                vk::Fence::null(),
            )
        }
        .unwrap();
        ring.released(observed).unwrap();
    }
    timeline.close();
    drop(ring);
    guest.terminate_tree_and_wait().unwrap();
}

#[test]
#[ignore = "requires a Vulkan GPU, Xvfb, and the layer built by cargo build -p polymer-hook-vulkan-layer"]
fn vulkan_guests_present_into_shared_images() {
    if std::env::var_os(GUEST).is_some() {
        let application = GuestApplication::start();
        while application.present().is_ok() {}
        return;
    }
    let program = Program {
        path: std::env::current_exe().unwrap(),
        arguments: [TEST, "--exact", "--ignored", "--nocapture"]
            .map(String::from)
            .into(),
        environment: vec![(OsString::from(GUEST), OsString::from("1"))],
        hook: GraphicsHook::Vulkan,
    };
    receive(program, |stream, pixels| {
        assert_eq!((stream.width, stream.height), (WIDTH, HEIGHT));
        for pixel in pixels.as_chunks::<4>().0 {
            for (channel, expected) in pixel.iter().zip(CLEARED) {
                assert!(channel.abs_diff(expected) <= 1, "pixel {pixel:?}");
            }
        }
    });
}

#[test]
#[ignore = "requires a Vulkan GPU, Xvfb, glxgears, and the hook built by cargo build -p polymer-hook-opengl32"]
fn opengl_guests_present_into_shared_images() {
    let program = Program {
        path: "/usr/bin/glxgears".into(),
        arguments: Vec::new(),
        environment: Vec::new(),
        hook: GraphicsHook::OpenGl,
    };
    receive(program, |stream, pixels| {
        let pixels = pixels.as_chunks::<4>().0;
        let red = pixels.iter().filter(|pixel| pixel[0] > 128).count();
        let lower = pixels[pixels.len() / 2..]
            .iter()
            .filter(|pixel| pixel[0] > 128)
            .count();
        assert!(
            lower * 2 > red,
            "the red gear is drawn low in a {}x{} frame",
            stream.width,
            stream.height
        );
        let dark = pixels
            .iter()
            .filter(|pixel| pixel[..3].iter().all(|&channel| channel < 16))
            .count();
        assert!(red > 0 && dark > 0, "{red} red and {dark} dark pixels");
    });
}
