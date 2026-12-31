import javax.inject.Inject
import org.gradle.process.ExecOperations

plugins {
    id("com.android.application")
    id("org.jetbrains.kotlin.plugin.compose")
}

val repo = rootDir.parentFile!!
// One version for the desktop and Android: the workspace's.
val cargoVersion = Regex("""\[workspace\.package\][^\[]*?\nversion = "(\d+)\.(\d+)\.(\d+)[^"]*"""")
    .find(providers.fileContents(layout.projectDirectory.file("../../Cargo.toml")).asText.get())!!
    .groupValues.drop(1).map(String::toInt)

// The release's tag, "v0.1.2" or "v0.1.2-preview.7"; none for a build of one's own.
val tag = providers.environmentVariable("TAGSMITH_TAG").getOrElse("")

// One kind of processor only, for its own APK or the emulator: -Pabis=x86_64.
val wanted = providers.gradleProperty("abis").getOrElse("arm64-v8a,armeabi-v7a,x86_64").split(",")

android {
    namespace = "com.saravix.halotagsmith"
    compileSdk {
        version = release(37) { minorApiLevel = 2 }
    }
    buildToolsVersion = "37.0.0"
    ndkVersion = "29.0.14206865"
    defaultConfig {
        applicationId = "com.saravix.halotagsmith"
        minSdk = 31
        targetSdk = 37
        versionCode = cargoVersion.let { (a, b, c) -> a * 10000 + b * 100 + c }
        versionName = tag.removePrefix("v").ifEmpty { cargoVersion.joinToString(".") }
        // JNA brings more, which core isn't built for.
        ndk.abiFilters += wanted
    }
    buildTypes {
        release {
            isMinifyEnabled = true
            isShrinkResources = true
            proguardFiles(getDefaultProguardFile("proguard-android-optimize.txt"), "proguard-rules.pro")
        }
    }
    buildFeatures.compose = true
    // Tagsmith updates itself, which Google Play forbids: -Pstore=play leaves
    // it out, permission included.
    if (providers.gradleProperty("store").orNull != "play") {
        listOf("debug", "release").forEach { sourceSets.getByName(it).manifest.srcFile("src/updates/AndroidManifest.xml") }
    }
}

/** Core for Android, one library for each kind of processor. */
abstract class BuildCore @Inject constructor(private val run: ExecOperations) : DefaultTask() {
    @get:Internal abstract val repo: DirectoryProperty
    @get:Input abstract val abis: ListProperty<String>
    @get:Input abstract val release: Property<Boolean>
    @get:Input abstract val ndk: Property<String>
    /** Core reads them while it is built. */
    @get:Input abstract val made: MapProperty<String, String>
    @get:InputFiles @get:PathSensitive(PathSensitivity.RELATIVE) abstract val sources: ConfigurableFileCollection
    @get:OutputDirectory abstract val out: DirectoryProperty

    @TaskAction
    fun build() {
        out.get().asFile.deleteRecursively()
        run.exec {
            workingDir = repo.get().asFile
            environment("ANDROID_NDK_HOME", ndk.get())
            environment(made.get())
            commandLine(
                listOf("cargo", "ndk", "-P", "31") + abis.get().flatMap { listOf("-t", it) } +
                    listOf("-o", out.get().asFile.path, "build", "--locked", "-p", "tagsmith-ffi", "--lib") +
                    if (release.get()) listOf("--release") else emptyList(),
            )
        }
    }
}

/** The Kotlin side of crates/tagsmith-ffi. */
abstract class MakeBindings @Inject constructor(private val run: ExecOperations) : DefaultTask() {
    @get:Internal abstract val repo: DirectoryProperty
    @get:InputFiles @get:PathSensitive(PathSensitivity.RELATIVE) abstract val sources: ConfigurableFileCollection
    @get:OutputDirectory abstract val out: DirectoryProperty

    @TaskAction
    fun make() {
        run.exec {
            workingDir = repo.get().asFile
            commandLine("sh", "scripts/kotlin-bindings.sh", out.get().asFile.path)
        }
    }
}

val rust = files(
    File(repo, "Cargo.lock"),
    fileTree(File(repo, "crates/tagsmith-core")) { exclude("tests/**") },
    fileTree(File(repo, "crates/tagsmith-ffi")) { exclude("tests/**") },
)

val bindings = tasks.register<MakeBindings>("makeBindings") {
    repo.set(rootDir.parentFile)
    sources.from(rust)
}

androidComponents {
    onVariants { variant ->
        val isRelease = variant.buildType == "release"
        val core = tasks.register<BuildCore>("buildCore${variant.name.replaceFirstChar(Char::uppercase)}") {
            repo.set(rootDir.parentFile)
            abis.set(wanted)
            release.set(isRelease)
            ndk.set(sdkComponents.ndkDirectory.map { it.asFile.path })
            for (name in listOf("TAGSMITH_TAG", "TAGSMITH_RELEASES")) {
                providers.environmentVariable(name).orNull?.let { made.put(name, it) }
            }
            sources.from(rust)
            // Two at once would only wait for cargo's lock.
            mustRunAfter(bindings)
        }
        variant.sources.jniLibs?.addGeneratedSourceDirectory(core, BuildCore::out)
        variant.sources.kotlin?.addGeneratedSourceDirectory(bindings, MakeBindings::out)
    }
}

dependencies {
    implementation(platform("androidx.compose:compose-bom:2026.12.00"))
    implementation("androidx.compose.material3:material3")
    implementation("androidx.compose.ui:ui")
    implementation("androidx.activity:activity-compose:1.13.1")
    implementation("androidx.lifecycle:lifecycle-viewmodel-compose:2.11.1")
    implementation("androidx.lifecycle:lifecycle-runtime-compose:2.11.1")
    implementation("org.jetbrains.kotlinx:kotlinx-coroutines-android:1.11.0")
    // UniFFI's Kotlin calls Rust through it.
    implementation("net.java.dev.jna:jna:5.19.1@aar")
}
