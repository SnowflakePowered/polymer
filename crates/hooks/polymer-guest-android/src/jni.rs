use crate::{surface::Surface, vfs::Vfs};
use ::jni::{
    JNIEnv,
    errors::Result,
    objects::{JClass, JObject, JObjectArray, JString},
    sys::jint,
};
use polymer_hook::android::ImportTable;
use polymer_ipc::LocalSocketListener;
use std::{fmt::Display, os::unix::net::UnixStream, path::Path};

/// The arguments of a call from Kotlin, read through its `JNIEnv`.
struct Arguments<'a, 'local>(&'a mut JNIEnv<'local>);

impl Arguments<'_, '_> {
    fn string(&mut self, value: &JString) -> Result<String> {
        Ok(self.0.get_string(value)?.into())
    }

    fn strings(&mut self, array: &JObjectArray) -> Result<Vec<String>> {
        let length = self.0.get_array_length(array)?;
        (0..length)
            .map(|index| {
                let element = JString::from(self.0.get_object_array_element(array, index)?);
                let text = self.string(&element);
                self.0.delete_local_ref(element)?;
                text
            })
            .collect()
    }

    /// Throws `result`'s error back to the caller, unless the call left an exception pending already.
    fn raise(self, result: Result<()>) {
        if let Err(error) = result
            && !self.0.exception_check().unwrap_or(true)
        {
            self.throw(error);
        }
    }

    /// Throws an `IllegalStateException` carrying `message` back to the caller.
    fn throw(self, message: impl Display) {
        let _ = self
            .0
            .throw_new("java/lang/IllegalStateException", message.to_string());
    }
}

#[unsafe(no_mangle)]
extern "system" fn Java_gg_polymer_frontend_guest_GuestSurface_substitute<'local>(
    mut env: JNIEnv<'local>,
    class: JClass<'local>,
    libraries: JString<'local>,
    session: JString<'local>,
    graphics: jint,
) {
    let mut arguments = Arguments(&mut env);
    let result = (|| {
        ImportTable::target(&arguments.string(&libraries)?);
        let session = arguments.string(&session)?;
        let env = &mut *arguments.0;
        let screen = env.get_static_method_id(&class, "screen", "(Landroid/view/Surface;)I")?;
        let window = env.get_static_method_id(&class, "window", "(I)Landroid/view/Surface;")?;
        Surface::substitute(
            env.new_global_ref(&class)?,
            screen,
            window,
            session,
            graphics,
        );
        Ok(())
    })();
    arguments.raise(result);
}

/// Opens this process's sockets in the host's `ipc` directory, and connects to the launcher's `hello`
/// socket, which reads this process's PID from the connection.
#[unsafe(no_mangle)]
extern "system" fn Java_gg_polymer_frontend_guest_GuestRuntime_join<'local>(
    mut env: JNIEnv<'local>,
    _class: JClass<'local>,
    ipc: JString<'local>,
    hello: JString<'local>,
) {
    let mut arguments = Arguments(&mut env);
    let strings = arguments
        .string(&ipc)
        .and_then(|ipc| Ok((ipc, arguments.string(&hello)?)));
    match strings {
        Err(error) => arguments.raise(Err(error)),
        Ok((ipc, socket)) => {
            LocalSocketListener::set_directory(ipc.into());
            if let Err(error) = UnixStream::connect(&socket) {
                arguments.throw(format_args!("{socket}: {error}"));
            }
        }
    }
}

#[unsafe(no_mangle)]
extern "system" fn Java_gg_polymer_frontend_guest_GuestFilesystem_configure<'local>(
    mut env: JNIEnv<'local>,
    _class: JClass<'local>,
    from: JObjectArray<'local>,
    to: JObjectArray<'local>,
    excluded: JObjectArray<'local>,
    endpoint: JString<'local>,
    socket: JString<'local>,
    libraries: JObjectArray<'local>,
) {
    let mut arguments = Arguments(&mut env);
    let result = (|| {
        let identities = arguments
            .strings(&from)?
            .into_iter()
            .zip(arguments.strings(&to)?)
            .collect();
        for library in arguments.strings(&libraries)? {
            ImportTable::target(&library);
        }
        Vfs::configure(
            identities,
            arguments.strings(&excluded)?,
            arguments.string(&endpoint)?,
            arguments.string(&socket)?,
        );
        Ok(())
    })();
    arguments.raise(result);
}

/// Starts the plugin's hook scripts, with `loader` as the class loader their `Hook.java` calls use.
#[unsafe(no_mangle)]
extern "system" fn Java_gg_polymer_frontend_guest_GuestScripts_start<'local>(
    mut env: JNIEnv<'local>,
    _class: JClass<'local>,
    session: JString<'local>,
    directory: JString<'local>,
    loader: JObject<'local>,
) {
    let mut arguments = Arguments(&mut env);
    let result = (|| {
        let session = arguments.string(&session)?;
        let directory = arguments.string(&directory)?;
        let loader = arguments.0.new_global_ref(loader)?;
        polymer_hook_script::Scripts::start_android(
            arguments.0.get_java_vm()?,
            loader,
            &session,
            Path::new(&directory),
        );
        Ok(())
    })();
    arguments.raise(result);
}
