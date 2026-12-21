plugins {
    id("com.android.application")
    id("org.jetbrains.kotlin.plugin.compose")
}

val repoRoot = rootDir.parentFile
val depsDir = file(System.getenv("LEITOR_DEPS") ?: File(repoRoot.parentFile, "leitor-deps"))
val generatedJniLibsDir = layout.buildDirectory.get().asFile.resolve("generated-jniLibs")
val generatedAssetsDir = layout.buildDirectory.get().asFile.resolve("generated-assets")

val stageNativeLibs by tasks.registering(Copy::class) {
    val profile = providers.gradleProperty("rustProfile").getOrElse("release")
    val rustSo = File(repoRoot, "target/aarch64-linux-android/$profile/libleitor.so")
    val bergamotSo = File(depsDir, "out/android/lib/libbergamot_shim.so")
    val pdfiumSo = File(depsDir, "pdfium-android-arm64/lib/libpdfium.so")
    from(rustSo, bergamotSo, pdfiumSo)
    into(File(generatedJniLibsDir, "arm64-v8a"))
}

val stageLargeAssets by tasks.registering {
    val dst = generatedAssetsDir
    outputs.dir(dst)
    doLast {
        val modelDst = File(dst, "model").apply { mkdirs() }
        val ocrDst = File(dst, "ocr").apply { mkdirs() }
        File(depsDir, "models/enpt-base").listFiles()?.forEach { f ->
            if (f.isFile) f.copyTo(File(modelDst, f.name), overwrite = true)
        }
        File(depsDir, "lexicon.sqlite").let { f ->
            if (f.isFile) f.copyTo(File(dst, f.name), overwrite = true)
        }
        File(depsDir, "ocr-models").listFiles()?.forEach { f ->
            if (f.isFile && f.extension == "onnx") f.copyTo(File(ocrDst, f.name), overwrite = true)
        }
    }
}

android {
    namespace = "br.leitor"
    compileSdk = 36

    defaultConfig {
        applicationId = "br.leitor"
        minSdk = 35
        targetSdk = 35
        versionCode = 2
        versionName = "0.2.0"
        ndk {
            abiFilters += "arm64-v8a"
        }
    }

    signingConfigs {
        getByName("debug") {
            storeFile = file("${System.getProperty("user.home")}/.android/debug.keystore")
            storePassword = "android"
            keyAlias = "androiddebugkey"
            keyPassword = "android"
        }
    }

    buildTypes {
        release {
            isMinifyEnabled = true
            isShrinkResources = true
            proguardFiles(
                getDefaultProguardFile("proguard-android-optimize.txt"),
                "proguard-rules.pro"
            )
            signingConfig = signingConfigs.getByName("debug")
        }
    }

    buildFeatures {
        compose = true
    }

    sourceSets {
        getByName("main") {
            jniLibs.directories.add(generatedJniLibsDir.absolutePath)
            assets.directories.add(generatedAssetsDir.absolutePath)
        }
    }

    packaging {
        jniLibs {
            useLegacyPackaging = true
        }
    }

    androidResources {
        noCompress += listOf("onnx", "bin", "spm", "sqlite")
    }

    compileOptions {
        sourceCompatibility = JavaVersion.VERSION_17
        targetCompatibility = JavaVersion.VERSION_17
    }
}

tasks.named("preBuild") {
    dependsOn(stageNativeLibs, stageLargeAssets)
}

dependencies {
    val bom = platform("androidx.compose:compose-bom:2025.06.00")
    implementation(bom)
    implementation("androidx.compose.ui:ui")
    implementation("androidx.compose.foundation:foundation")
    implementation("androidx.compose.material3:material3")
    implementation("androidx.activity:activity-compose:1.10.1")
    implementation("androidx.lifecycle:lifecycle-runtime-compose:2.9.1")
    implementation("androidx.lifecycle:lifecycle-viewmodel-compose:2.9.1")
    implementation("androidx.core:core-ktx:1.16.0")
    implementation("androidx.profileinstaller:profileinstaller:1.4.1")
    testImplementation("junit:junit:4.13.2")
}
