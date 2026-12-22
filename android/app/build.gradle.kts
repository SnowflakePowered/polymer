plugins {
    id("com.android.application")
    id("org.jetbrains.kotlin.android")
}

android {
    namespace = "gg.polymer"
    compileSdk = 36
    ndkVersion = "30.0.16248370"

    defaultConfig {
        applicationId = "gg.polymer"
        minSdk = 30
        targetSdk = 36
        versionCode = 1
        versionName = "0.1.0"
        ndk {
            abiFilters += "arm64-v8a"
        }
    }

    androidResources {
        additionalParameters += listOf("--package-id", "0x7e", "--allow-reserved-package-id")
    }


    packaging {
        jniLibs {
            useLegacyPackaging = true
        }
    }

    compileOptions {
        sourceCompatibility = JavaVersion.VERSION_17
        targetCompatibility = JavaVersion.VERSION_17
    }
}

kotlin {
    compilerOptions {
        jvmTarget.set(org.jetbrains.kotlin.gradle.dsl.JvmTarget.JVM_17)
    }
}

val rustlsPlatformVerifier = providers.fileContents(rootProject.layout.projectDirectory.file("../Cargo.lock")).asText.map { lock ->
    Regex("name = \"rustls-platform-verifier-android\"\\r?\\nversion = \"([^\"]+)\"").find(lock)!!.groupValues[1]
}

dependencies {
    implementation("androidx.appcompat:appcompat:1.7.1")
    implementation("androidx.games:games-activity:4.4.0")
    implementation(rustlsPlatformVerifier.map { "org.rustls:rustls-platform-verifier:$it" })
}

val cargoTarget = rootProject.layout.buildDirectory.dir("cargo")
val v8Mirror = "https://github.com/SnowflakePowered/rusty_v8/releases/download"

val cargoBuild by tasks.registering(Exec::class) {
    val windows = System.getProperty("os.name").startsWith("Windows")
    val host = when {
        windows -> "windows-x86_64"
        System.getProperty("os.name").startsWith("Mac") -> "darwin-x86_64"
        else -> "linux-x86_64"
    }
    val bin = androidComponents.sdkComponents.ndkDirectory.map {
        it.dir("toolchains/llvm/prebuilt/$host/bin").asFile
    }
    workingDir = rootDir.parentFile
    commandLine(
        "cargo", "+stable", "build", "-p", "polymer-guest-android", "--release",
        "--target", "aarch64-linux-android",
    )
    doFirst {
        environment("CARGO_TARGET_DIR", cargoTarget.get().asFile)
        val tools = bin.get()
        environment("CC_aarch64_linux_android", tools.resolve(if (windows) "clang.exe" else "clang").invariantSeparatorsPath)
        environment("CXX_aarch64_linux_android", tools.resolve(if (windows) "clang++.exe" else "clang++").invariantSeparatorsPath)
        environment("AR_aarch64_linux_android", tools.resolve(if (windows) "llvm-ar.exe" else "llvm-ar").invariantSeparatorsPath)
        environment("CFLAGS_aarch64_linux_android", "--target=aarch64-linux-android30")
        environment("CXXFLAGS_aarch64_linux_android", "--target=aarch64-linux-android30")
        environment("LIBCLANG_PATH", tools.invariantSeparatorsPath)
        environment("BINDGEN_EXTRA_CLANG_ARGS_aarch64_linux_android", "--target=aarch64-linux-android30 --sysroot=" + tools.resolve("../sysroot").normalize().invariantSeparatorsPath)
        environment(
            "CARGO_TARGET_AARCH64_LINUX_ANDROID_LINKER",
            bin.get().resolve(if (windows) "aarch64-linux-android30-clang.cmd" else "aarch64-linux-android30-clang"),
        )
    }
}

val guiBuild by tasks.registering(Exec::class) {
    dependsOn(cargoBuild)
    workingDir = rootDir.parentFile
    commandLine(
        "cargo", "+stable", "rustc", "-p", "polymer-gui", "--lib", "--release",
        "--target", "aarch64-linux-android", "--crate-type", "cdylib",
        "--", "-C", "link-arg=-Wl,--no-undefined",
    )
    doFirst {
        environment(cargoBuild.get().environment)
        val tools = File(cargoBuild.get().environment.getValue("CC_aarch64_linux_android").toString()).parentFile
        val runtime = tools.resolve("../lib/clang").listFiles().orEmpty()
            .map { it.resolve("lib/linux/libclang_rt.builtins-aarch64-android.a") }
            .single { it.isFile }
        args("-C", "link-arg=${runtime.invariantSeparatorsPath}")
        environment("GN_ARGS", "use_custom_libcxx=false")
        environment("CXXSTDLIB", "c++_static")
        if (System.getenv("RUSTY_V8_ARCHIVE") == null) {
            environment("RUSTY_V8_MIRROR", v8Mirror)
            environment("RUSTY_V8_MIRROR_TAG", "v158.1.0-ndk")
        }
    }
}

abstract class RustLibraries : DefaultTask() {
    @get:InputFiles
    abstract val libraries: ConfigurableFileCollection

    @get:OutputDirectory
    abstract val output: DirectoryProperty

    @TaskAction
    fun copy() {
        val abi = output.get().dir("arm64-v8a").asFile
        abi.deleteRecursively()
        abi.mkdirs()
        libraries.filter { it.exists() }.forEach { it.copyTo(abi.resolve(it.name)) }
    }
}

val rustLibraries by tasks.registering(RustLibraries::class) {
    dependsOn(cargoBuild, guiBuild)
    val release = cargoTarget.map { it.dir("aarch64-linux-android/release") }
    libraries.from(
        release.map { it.file("libpolymer_guest.so") },
        release.map { it.file("libpolymer_gui.so") },
    )
    output.set(layout.buildDirectory.dir("rust/jniLibs"))
}

androidComponents {
    onVariants { variant ->
        variant.sources.jniLibs?.addGeneratedSourceDirectory(rustLibraries, RustLibraries::output)
    }
}
