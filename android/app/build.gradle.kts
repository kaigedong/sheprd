plugins {
    alias(libs.plugins.android.application)
    alias(libs.plugins.kotlin.android)
    alias(libs.plugins.kotlin.compose)
    alias(libs.plugins.kotlin.serialization)
}

if (file("google-services.json").exists()) {
    apply(plugin = "com.google.gms.google-services")
}

android {
    namespace = "org.sheprd.remote"
    compileSdk = 36
    // Strips the libraries it packages; without it they ship with their symbols, ten times the size.
    ndkVersion = libs.versions.ndk.get()

    val ciVersionCode = System.getenv("ANDROID_VERSION_CODE")?.toIntOrNull()?.coerceAtLeast(1) ?: 1
    val ciPlayVersionCode = System.getenv("ANDROID_PLAY_VERSION_CODE")?.toIntOrNull()?.coerceAtLeast(1) ?: ciVersionCode
    val ciVersionName = System.getenv("ANDROID_VERSION_NAME")?.takeIf { it.isNotBlank() } ?: "1.0.0"

    val releaseKeystorePath = System.getenv("ANDROID_KEYSTORE_PATH")
    val releaseKeystorePassword = System.getenv("ANDROID_KEYSTORE_PASSWORD")
    val releaseKeyAlias = System.getenv("ANDROID_KEY_ALIAS")
    val releaseKeyPassword = System.getenv("ANDROID_KEY_PASSWORD")
    // An explicitly configured shared debug keystore must exist: silently falling back to the
    // computer's own debug key would build an OTA that cannot upgrade the installed debug app.
    val sharedDebugKeystore = System.getenv("ANDROID_DEBUG_KEYSTORE_PATH")
        ?.takeIf { it.isNotBlank() }
        ?.let { file(it) }
        ?.also { require(it.isFile) { "ANDROID_DEBUG_KEYSTORE_PATH points to a missing file: $it" } }
        ?: File(System.getProperty("user.home"), ".config/sheprd/android-debug.keystore").takeIf { it.isFile }
    val hasReleaseSigning = !releaseKeystorePath.isNullOrBlank() &&
        !releaseKeystorePassword.isNullOrBlank() &&
        !releaseKeyAlias.isNullOrBlank() &&
        !releaseKeyPassword.isNullOrBlank()

    defaultConfig {
        applicationId = "org.sheprd.remote"
        minSdk = 29
        targetSdk = 36
        versionCode = ciVersionCode
        versionName = ciVersionName

        testInstrumentationRunner = "androidx.test.runner.AndroidJUnitRunner"
        vectorDrawables {
            useSupportLibrary = true
        }
    }

    signingConfigs {
        // Private debug key shared across the developer's own computers, kept out of
        // the public repo: a debug OTA built anywhere then upgrades the installed `.debug` app in
        // place and keeps its pairings. Without it, AGP's per-computer debug key is used.
        if (sharedDebugKeystore != null) {
            getByName("debug") {
                storeFile = sharedDebugKeystore
                storePassword = System.getenv("ANDROID_DEBUG_KEYSTORE_PASSWORD") ?: "android"
                keyAlias = System.getenv("ANDROID_DEBUG_KEY_ALIAS") ?: "androiddebugkey"
                keyPassword = System.getenv("ANDROID_DEBUG_KEY_PASSWORD") ?: "android"
            }
        }
        if (hasReleaseSigning) {
            create("release") {
                storeFile = file(releaseKeystorePath!!)
                storePassword = releaseKeystorePassword
                keyAlias = releaseKeyAlias
                keyPassword = releaseKeyPassword
                enableV1Signing = true
                enableV2Signing = true
                enableV3Signing = true
                enableV4Signing = true
            }
        }
    }

    flavorDimensions += "distribution"
    productFlavors {
        create("direct") {
            dimension = "distribution"
            isDefault = true
            buildConfigField("boolean", "ALLOW_IN_APP_APK_INSTALL", "true")
        }
        create("play") {
            dimension = "distribution"
            versionCode = ciPlayVersionCode
            buildConfigField("boolean", "ALLOW_IN_APP_APK_INSTALL", "false")
        }
    }

    buildTypes {
        release {
            isMinifyEnabled = true
            isShrinkResources = true
            if (hasReleaseSigning) {
                signingConfig = signingConfigs.getByName("release")
            }
            proguardFiles(
                getDefaultProguardFile("proguard-android-optimize.txt"),
                "proguard-rules.pro",
            )
        }
        debug {
            applicationIdSuffix = ".debug"
            versionNameSuffix = "-debug"
        }
        create("benchmark") {
            initWith(getByName("release"))
            signingConfig = signingConfigs.getByName("debug")
            matchingFallbacks += listOf("release")
            applicationIdSuffix = ".debug"
            versionNameSuffix = "-perf"
            isDebuggable = false
            isMinifyEnabled = true
            isShrinkResources = true
        }
    }

    dependenciesInfo {
        includeInApk = false
        includeInBundle = false
    }

    compileOptions {
        sourceCompatibility = JavaVersion.VERSION_21
        targetCompatibility = JavaVersion.VERSION_21
    }

    kotlinOptions {
        jvmTarget = "21"
    }

    testOptions {
        unitTests.isIncludeAndroidResources = true
    }

    buildFeatures {
        compose = true
        buildConfig = true
    }

    packaging {
        resources {
            excludes += "/META-INF/{AL2.0,LGPL2.1}"
            excludes += "/META-INF/versions/9/OSGI-INF/MANIFEST.MF"
        }
    }
}

composeCompiler {
    stabilityConfigurationFiles.add(layout.projectDirectory.file("compose_compiler_config.conf"))
}

// Tests that draw run in one variant; the plugin names its configuration only later.
val testDirectDebugImplementation = configurations.maybeCreate("testDirectDebugImplementation")

// The Android framework Robolectric runs, fetched and cached by Gradle; left to
// Robolectric, each CI run downloads it again, and that download fails at times.
val robolectricSdk = configurations.create("robolectricSdk") { isTransitive = false }

dependencies {
    implementation(project(":core-model"))
    implementation(project(":core-tunnel"))
    implementation(project(":core-nearby"))
    implementation(project(":core-relay"))
    implementation(project(":core-terminal"))
    implementation(project(":core-github"))
    implementation(project(":core-voice"))
    implementation(project(":core-fleet-log"))
    implementation(project(":core-luau"))

    implementation(libs.androidx.core.ktx)
    implementation(libs.androidx.appcompat)
    implementation(libs.androidx.activity.compose)
    implementation(libs.androidx.lifecycle.runtime.ktx)
    implementation(libs.androidx.lifecycle.runtime.compose)
    implementation(libs.androidx.lifecycle.viewmodel.compose)
    implementation(libs.androidx.navigation.compose)
    implementation(libs.androidx.biometric)
    implementation(libs.androidx.browser)
    implementation(libs.androidx.webkit)
    implementation(libs.androidx.datastore.preferences)

    implementation(platform(libs.androidx.compose.bom))
    implementation(libs.androidx.compose.ui)
    implementation(libs.androidx.compose.ui.graphics)
    implementation(libs.androidx.compose.ui.tooling.preview)
    implementation(libs.androidx.compose.material3)
    implementation(libs.androidx.compose.material3.window.size)
    implementation(libs.androidx.compose.material3.adaptive)
    implementation(libs.androidx.compose.material.icons.extended)
    implementation(libs.androidx.compose.foundation)

    implementation(libs.androidx.glance.appwidget)
    implementation(libs.androidx.glance.material3)

    implementation(libs.androidx.camera.core)
    implementation(libs.androidx.camera.camera2)
    implementation(libs.androidx.camera.lifecycle)
    implementation(libs.androidx.camera.view)
    implementation(libs.zxing.core)

    implementation(libs.coil.compose)
    implementation(libs.coil.network.okhttp)
    implementation(libs.firebase.messaging)
    implementation(libs.androidx.profileinstaller)
    implementation(libs.okhttp)
    implementation(libs.bouncycastle.prov)
    implementation(libs.kotlinx.coroutines.android)
    implementation(libs.kotlinx.serialization.json)

    // Google Play's rating prompt, in the build Google Play installs.
    "playImplementation"(libs.play.review.ktx)

    debugImplementation(libs.androidx.compose.ui.tooling)
    androidTestImplementation(libs.androidx.test.runner)
    androidTestImplementation(libs.androidx.test.core)
    androidTestImplementation(libs.junit)
    testImplementation(libs.junit)
    testImplementation(libs.kotlinx.coroutines.test)
    testDirectDebugImplementation(platform(libs.androidx.compose.bom))
    testDirectDebugImplementation(libs.androidx.compose.ui.test.junit4)
    testDirectDebugImplementation(libs.robolectric)
    robolectricSdk(libs.robolectric.sdk35)
}

val stageRobolectricSdk = tasks.register<Sync>("stageRobolectricSdk") {
    from(robolectricSdk)
    into(layout.buildDirectory.dir("robolectric-sdk"))
}

// The Design Catalog, in debug builds only, runs the components both apps and
// the desktop are tested on.
val stageFixtures = tasks.register<Sync>("stageComponentFixtures") {
    from(rootDir.resolve("../design/components/fixtures")) { include("*.luau") }
    into(layout.buildDirectory.dir("generated/fixtures/component-fixtures"))
}
android.sourceSets["debug"].assets.srcDir(layout.buildDirectory.dir("generated/fixtures"))
tasks.named("preBuild") { dependsOn(stageFixtures) }

// Draws components on this computer: Robolectric's graphics and the Luau VM
// built for it. One variant is enough.
tasks.withType<Test>().matching { it.name == "testDirectDebugUnitTest" }.configureEach {
    dependsOn(":core-luau:buildHostLuau", stageRobolectricSdk)
    // Robolectric reads its framework from there and downloads nothing.
    systemProperty("robolectric.offline", "true")
    systemProperty("robolectric.dependency.dir", layout.buildDirectory.dir("robolectric-sdk").get().asFile.path)
    val luau = project(":core-luau").layout.buildDirectory.file("host-luau/${System.mapLibraryName("sheprd_luau")}")
    systemProperty("sheprd.luau.library", luau.get().asFile.path)
    // Where to write pictures of them (`-Psheprd.shots=DIR`); none otherwise.
    (findProperty("sheprd.shots") as String?)?.let {
        systemProperty("sheprd.shots", it)
        outputs.upToDateWhen { false }
    }
}
