plugins {
    id("com.android.application")
}

// CI gives the version. A local build has version code 1.
val valeVersionName = providers.gradleProperty("valeVersionName").getOrElse("0.0.0")
val valeVersionCode = providers.gradleProperty("valeVersionCode").getOrElse("1").toInt()
// The Vale key signs a release build. Without it, the debug key signs it.
val keystore = providers.environmentVariable("VALE_KEYSTORE").orNull
// The ABI of the native library. The emulator of CI uses x86_64.
val valeAbi = providers.gradleProperty("valeAbi").getOrElse("arm64-v8a")

android {
    namespace = "dev.vale.app"
    compileSdk = 36
    ndkVersion = "30.0.16248370"

    defaultConfig {
        applicationId = "dev.vale.app"
        minSdk = 29
        targetSdk = 36
        versionCode = valeVersionCode
        versionName = valeVersionName
        testInstrumentationRunner = "androidx.test.runner.AndroidJUnitRunner"
        ndk {
            abiFilters += valeAbi
        }
    }

    // The tests use the library of the release build.
    testBuildType = "release"

    signingConfigs {
        if (keystore != null) {
            create("vale") {
                storeFile = file(keystore)
                storePassword = providers.environmentVariable("VALE_KEYSTORE_PASSWORD").get()
                keyAlias = providers.environmentVariable("VALE_KEY_ALIAS").get()
                keyPassword = providers.environmentVariable("VALE_KEY_PASSWORD").get()
            }
        }
    }

    buildTypes {
        release {
            signingConfig = signingConfigs.findByName("vale") ?: signingConfigs.getByName("debug")
        }
    }

    sourceSets {
        getByName("main") {
            res.directories.add(layout.buildDirectory.dir("generated/icon").get().asFile.path)
        }
    }
}

dependencies {
    implementation("androidx.appcompat:appcompat:1.7.1")
    implementation("androidx.core:core:1.17.0")
    // The version of the C code in the crate android-activity.
    implementation("androidx.games:games-activity:4.4.0")
    androidTestImplementation("androidx.test.ext:junit:1.2.1")
    androidTestImplementation("androidx.test:runner:1.6.2")
}

// The app icon is the icon of the iOS app.
val copyIcon by tasks.registering(Copy::class) {
    from("../../ios/Assets.xcassets/AppIcon.appiconset/icon-1024.png")
    into(layout.buildDirectory.dir("generated/icon/mipmap-xxxhdpi"))
    rename { "ic_launcher.png" }
}

val buildRust by tasks.registering(Exec::class) {
    commandLine("../build-rust.sh")
    environment("VALE_ANDROID_ABI", valeAbi)
}

tasks.named("preBuild") {
    dependsOn(copyIcon, buildRust)
}
