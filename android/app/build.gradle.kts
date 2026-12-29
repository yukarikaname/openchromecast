import java.util.Properties

plugins {
  alias(libs.plugins.android.application)
  alias(libs.plugins.compose.compiler)
  alias(libs.plugins.kotlin.serialization)
}

// The upload key is a secret and is not in the tree: `keystore.properties` beside this project names the
// keystore, its passwords and its alias, and a checkout without it still builds a debug APK.
val signing = Properties().apply {
  val file = rootProject.file("keystore.properties")
  if (file.exists()) file.inputStream().use { load(it) }
}
val hasSigning = signing.getProperty("storeFile") != null

android {
  namespace = "io.github.yukarikaname.openchromecast"
  compileSdk = 37
  // The 37.1 minor platform: Compose 1.13 needs it and the SDK has it installed.
  compileSdkMinor = 1
  defaultConfig {
    applicationId = "io.github.yukarikaname.openchromecast"
    minSdk = 26
    targetSdk = 37
    versionCode = 5
    versionName = "1.3.0"
    // The receiver is built for the three ABIs build-rust.sh cross-compiles. Without this the bundle
    // also carries ABIs that a dependency ships libraries for (x86, and armv7 before build-rust.sh
    // built it), and Play would hand a device an APK whose libopenchromecast.so is not in it.
    ndk { abiFilters += listOf("arm64-v8a", "armeabi-v7a", "x86_64") }
  }

  signingConfigs {
    if (hasSigning) {
      create("release") {
        storeFile = rootProject.file(signing.getProperty("storeFile"))
        storePassword = signing.getProperty("storePassword")
        keyAlias = signing.getProperty("keyAlias")
        keyPassword = signing.getProperty("keyPassword")
      }
    }
  }

  buildTypes {
    release {
      // Google Play takes the bundle; both artifacts are signed with the upload key.
      signingConfig = if (hasSigning) signingConfigs.getByName("release") else null
      isMinifyEnabled = true
      isShrinkResources = true
      proguardFiles(getDefaultProguardFile("proguard-android-optimize.txt"), "proguard-rules.pro")
    }
  }
  compileOptions {
    sourceCompatibility = JavaVersion.VERSION_17
    targetCompatibility = JavaVersion.VERSION_17
  }
  buildFeatures {
    compose = true
    aidl = false
    buildConfig = false
    shaders = false
  }

  packaging {
    resources {
      excludes += "/META-INF/{AL2.0,LGPL2.1}"
    }
  }
}

kotlin {
  jvmToolchain(17)
}

dependencies {
  val composeBom = platform(libs.androidx.compose.bom)
  implementation(composeBom)
  androidTestImplementation(composeBom)

  // Core Android dependencies
  implementation(libs.androidx.core.ktx)
  implementation(libs.androidx.lifecycle.runtime.ktx)
  implementation(libs.androidx.activity.compose)

  // Arch Components
  implementation(libs.androidx.lifecycle.runtime.compose)
  implementation(libs.androidx.lifecycle.viewmodel.compose)

  // Compose
  implementation(libs.androidx.compose.ui)
  implementation(libs.androidx.compose.ui.tooling.preview)
  implementation(libs.androidx.compose.material3)
  // The expressive transitions: AnimatedContent and friends, versioned by the BOM above.
  implementation("androidx.compose.animation:animation")
  // The player: Android has no mpv, so ExoPlayer is what the receiver drives.
  implementation(libs.androidx.media3.exoplayer)
  // HLS is its own module, and Home Assistant casts its cameras as HLS.
  implementation(libs.androidx.media3.exoplayer.hls)
  implementation(libs.androidx.media3.ui)
  implementation(libs.androidx.media3.session)
  // Tooling
  debugImplementation(libs.androidx.compose.ui.tooling)
  // Instrumented tests
  androidTestImplementation(libs.androidx.compose.ui.test.junit4)
  debugImplementation(libs.androidx.compose.ui.test.manifest)

  // Local tests: jUnit, coroutines, Android runner
  testImplementation(libs.junit)
  testImplementation(libs.kotlinx.coroutines.test)

  // Instrumented tests: jUnit rules and runners
  androidTestImplementation(libs.androidx.test.core)
  androidTestImplementation(libs.androidx.test.ext.junit)
  androidTestImplementation(libs.androidx.test.runner)
  androidTestImplementation(libs.androidx.test.espresso.core)

  // Navigation
  implementation(libs.androidx.navigation3.ui)
  implementation(libs.androidx.navigation3.runtime)
  implementation(libs.androidx.lifecycle.viewmodel.navigation3)
}
