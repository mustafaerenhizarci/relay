plugins {
    alias(libs.plugins.android.application)
    alias(libs.plugins.kotlin.compose)
    alias(libs.plugins.protobuf)
}

val versionNameProp = providers.gradleProperty("VERSION_NAME").get()

/** 0.1.2 -> 102 (major * 10000 + minor * 100 + patch). */
fun versionCodeOf(name: String): Int {
    val (major, minor, patch) = name.split(".").map { it.takeWhile(Char::isDigit).toIntOrNull() ?: 0 }
    return maxOf(1, major * 10000 + minor * 100 + patch)
}

android {
    namespace = "dev.relay.app"
    compileSdk = 37
    compileSdkMinor = 1

    defaultConfig {
        applicationId = "dev.relay.app"
        minSdk = 28
        targetSdk = 36
        versionName = versionNameProp
        versionCode = versionCodeOf(versionNameProp)
    }

    signingConfigs {
        create("release") {
            val keystore = System.getenv("RELAY_KEYSTORE_FILE")
            if (keystore != null) {
                storeFile = file(keystore)
                storePassword = System.getenv("RELAY_KEYSTORE_PASSWORD")
                keyAlias = System.getenv("RELAY_KEY_ALIAS")
                keyPassword = System.getenv("RELAY_KEY_PASSWORD")
            }
        }
    }

    buildTypes {
        release {
            isMinifyEnabled = true
            isShrinkResources = true
            proguardFiles(getDefaultProguardFile("proguard-android-optimize.txt"), "proguard-rules.pro")
            signingConfig = if (System.getenv("RELAY_KEYSTORE_FILE") != null) {
                signingConfigs.getByName("release")
            } else {
                signingConfigs.getByName("debug")
            }
        }
    }

    buildFeatures {
        compose = true
        buildConfig = true
    }

    sourceSets {
        getByName("main") {
            // `proto` is added to each source set by the protobuf plugin.
            (this as ExtensionAware).extensions.getByName<SourceDirectorySet>("proto").srcDir("../../proto")
        }
    }

    compileOptions {
        sourceCompatibility = JavaVersion.VERSION_17
        targetCompatibility = JavaVersion.VERSION_17
    }
}

protobuf {
    protoc { artifact = libs.protobuf.protoc.get().toString() }
    generateProtoTasks {
        all().forEach { task ->
            task.builtins {
                create("java") { option("lite") }
            }
        }
    }
}

dependencies {
    implementation(libs.androidx.core.ktx)
    implementation(libs.androidx.activity.compose)
    implementation(libs.androidx.lifecycle.viewmodel.compose)
    implementation(libs.androidx.lifecycle.runtime.compose)
    implementation(platform(libs.compose.bom))
    implementation(libs.compose.ui)
    implementation(libs.compose.ui.tooling.preview)
    implementation(libs.compose.material3)
    implementation(libs.compose.material.icons)
    implementation(libs.kotlinx.coroutines.android)
    implementation(libs.protobuf.javalite)
    implementation(libs.play.code.scanner)
    debugImplementation(libs.compose.ui.tooling)
}
