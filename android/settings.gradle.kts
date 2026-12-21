pluginManagement {
    repositories {
        google()
        mavenCentral()
        gradlePluginPortal()
    }
}

val rustlsPlatformVerifier = providers.exec {
    commandLine(
        "cargo", "+stable", "metadata", "--format-version", "1",
        "--filter-platform", "aarch64-linux-android",
        "--manifest-path", rootDir.resolve("../bins/polymer-gui/Cargo.toml").path,
    )
}.standardOutput.asText.map { metadata ->
    @Suppress("UNCHECKED_CAST")
    val packages = (groovy.json.JsonSlurper().parseText(metadata) as Map<String, Any>)["packages"] as List<Map<String, Any>>
    File(packages.single { it["name"] == "rustls-platform-verifier-android" }["manifest_path"] as String).resolveSibling("maven")
}

dependencyResolutionManagement {
    repositoriesMode.set(RepositoriesMode.FAIL_ON_PROJECT_REPOS)
    repositories {
        google()
        mavenCentral()
        maven {
            url = uri(rustlsPlatformVerifier.get())
            metadataSources.artifact()
        }
    }
}

rootProject.name = "polymer-android"
include(":app")
