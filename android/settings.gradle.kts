pluginManagement {
    repositories {
        google {
            content {
                includeGroupByRegex("com\\.android.*")
                includeGroupByRegex("com\\.google.*")
                includeGroupByRegex("androidx.*")
            }
        }
        // Shared GitHub runner IPs hit Maven Central's rate limit. Prefer Google's
        // Central mirror for both plugins and libraries, keeping Central for misses.
        if (providers.environmentVariable("GITHUB_ACTIONS").orNull == "true") {
            maven("https://maven-central.storage-download.googleapis.com/maven2/")
        }
        mavenCentral()
        gradlePluginPortal()
    }
}

dependencyResolutionManagement {
    repositoriesMode.set(RepositoriesMode.FAIL_ON_PROJECT_REPOS)
    repositories {
        google()
        if (providers.environmentVariable("GITHUB_ACTIONS").orNull == "true") {
            maven("https://maven-central.storage-download.googleapis.com/maven2/")
        }
        mavenCentral()
    }
}

rootProject.name = "SheprdAndroid"

include(":core-tunnel")
include(":core-model")
include(":core-nearby")
include(":core-relay")
include(":core-terminal")
include(":core-github")
include(":core-voice")
include(":core-fleet-log")
include(":core-luau")
include(":app")
