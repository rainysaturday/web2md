plugins {
    id("com.android.library")
    id("org.jetbrains.kotlin.android")
}

android {
    namespace = "com.web2md"
    compileSdk = 34

    defaultConfig {
        minSdk = 24
        // The JNI rules must travel with the AAR so that app consumers keep
        // the native method names.
        consumerProguardFiles("consumer-rules.pro")
    }

    buildTypes {
        release {
            isMinifyEnabled = false
        }
    }

    compileOptions {
        sourceCompatibility = JavaVersion.VERSION_1_8
        targetCompatibility = JavaVersion.VERSION_1_8
    }

    kotlinOptions {
        jvmTarget = "1.8"
    }
}

// The native libraries are built by `scripts/build-android.sh` and copied into
// src/main/jniLibs/<abi>/libweb2md.so, which is where Gradle picks them up.
