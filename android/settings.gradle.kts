pluginManagement {
    repositories {
        google()
        mavenCentral()
        gradlePluginPortal()
    }
}

dependencyResolutionManagement {
    repositoriesMode.set(RepositoriesMode.FAIL_ON_PROJECT_REPOS)
    repositories {
        google()
        mavenCentral()
    }
}

rootProject.name = "web2md-android"

// `:web2md` is the Android library (AAR) that wraps the native `libweb2md.so`.
include(":web2md")
// `:app` is a tiny sample app showing how to call the wrapper.
include(":app")
