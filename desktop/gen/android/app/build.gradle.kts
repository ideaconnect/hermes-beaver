import java.util.Properties
import org.jetbrains.kotlin.gradle.dsl.JvmTarget

plugins {
    id("com.android.application")
    id("org.jetbrains.kotlin.android")
    id("rust")
}

val crateVersion = Regex("(?m)^version = \"(\\d+\\.\\d+\\.\\d+)\"")
    .find(rootProject.file("../../Cargo.toml").readText())!!.groupValues[1]

// The key that signs releases, made by `make android-apk`. Without it a release stays unsigned.
val signing = Properties().apply {
    val propFile = rootProject.file("../../../secrets/android.properties")
    if (propFile.exists()) {
        propFile.inputStream().use { load(it) }
    }
}

android {
    compileSdk = 37
    namespace = "tech.idct.hermes_beaver"
    defaultConfig {
        manifestPlaceholders["usesCleartextTraffic"] = "false"
        applicationId = "tech.idct.hermes_beaver"
        minSdk = 24
        // Not 37: from there Android blocks LAN addresses until the user grants
        // ACCESS_LOCAL_NETWORK, and the connection just times out.
        targetSdk = 36
        // 0.1.0 -> 1000, as Tauri counts.
        versionCode = crateVersion.split(".").fold(0) { n, part -> n * 1000 + part.toInt() }
        versionName = crateVersion
    }
    if (!signing.isEmpty) {
        signingConfigs.create("release") {
            storeFile = rootProject.file("../../../secrets/android.jks")
            storePassword = signing.getProperty("password")
            keyAlias = "hermes-beaver"
            keyPassword = signing.getProperty("password")
        }
    }
    buildTypes {
        getByName("debug") {
            manifestPlaceholders["usesCleartextTraffic"] = "true"
            isDebuggable = true
            isJniDebuggable = true
            isMinifyEnabled = false
            packaging {
                jniLibs.keepDebugSymbols.add("*/arm64-v8a/*.so")
                jniLibs.keepDebugSymbols.add("*/armeabi-v7a/*.so")
                jniLibs.keepDebugSymbols.add("*/x86/*.so")
                jniLibs.keepDebugSymbols.add("*/x86_64/*.so")
            }
        }
        getByName("release") {
            signingConfig = signingConfigs.findByName("release")
            optimization {
               enable = true
            }
            proguardFiles(
                *fileTree(".") {
                  include("**/*.pro")
                  exclude("build/**")
                }.files.toTypedArray()
            )
        }
    }
    compileOptions {
        sourceCompatibility = JavaVersion.VERSION_1_8
        targetCompatibility = JavaVersion.VERSION_1_8
    }
    buildFeatures {
        buildConfig = true
    }
}

kotlin {
    compilerOptions {
        jvmTarget = JvmTarget.JVM_1_8
    }
}

rust {
    rootDirRel = "../../../"
}

dependencies {
    implementation("androidx.webkit:webkit:1.14.0")
    implementation("androidx.appcompat:appcompat:1.7.1")
    implementation("androidx.activity:activity-ktx:1.10.1")
    implementation("com.google.android.material:material:1.12.0")
    implementation("androidx.lifecycle:lifecycle-process:2.10.0")
    testImplementation("junit:junit:4.13.2")
    androidTestImplementation("androidx.test.ext:junit:1.1.4")
    androidTestImplementation("androidx.test.espresso:espresso-core:3.5.0")
}

apply(from = file("tauri.build.gradle.kts"))
