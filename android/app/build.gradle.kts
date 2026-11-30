import java.net.Authenticator
import java.net.PasswordAuthentication
import java.net.URI
import java.security.MessageDigest
import java.util.Base64
import java.util.zip.GZIPInputStream

plugins {
    alias(libs.plugins.android.application)
    alias(libs.plugins.kotlin.compose)
    alias(libs.plugins.kotlin.serialization)
}

// Everything the build bakes in comes from the environment (GitHub Actions: build.yml), with defaults that build anywhere.
fun env(name: String, default: String = ""): String = System.getenv(name)?.takeIf { it.isNotBlank() } ?: default
fun quoted(value: String) = "\"" + value.replace("\\", "\\\\").replace("\"", "\\\"") + "\""

// The release key (GitHub secrets, decoded to a file by the workflow). Without it, release builds are signed with the
// debug key, so a build without secrets still installs (but never updates an app signed with the release key).
val keystoreFile = env("ANDROID_KEYSTORE_FILE")
val releaseKey = keystoreFile.isNotEmpty() && file(keystoreFile).exists()

android {
    namespace = "dev.launchpad.android"
    compileSdk {
        version = release(37) { minorApiLevel = 2 }
    }

    defaultConfig {
        applicationId = "dev.launchpad.android"
        minSdk = 29
        targetSdk = 37
        versionCode = env("LAUNCHPAD_ANDROID_VERSION_CODE", "1").toInt()
        versionName = env("LAUNCHPAD_ANDROID_VERSION", "0.0.0-dev")
        // The shared public Hugging Face OAuth app (PKCE, no secret): the same as the Chrome extension and the desktop companion.
        buildConfigField("String", "HF_CLIENT_ID", quoted(env("LAUNCHPAD_HF_CLIENT_ID")))
        // "release" or "main": which GitHub release the update check reads.
        buildConfigField("String", "CHANNEL", quoted(env("LAUNCHPAD_ANDROID_CHANNEL", "dev")))
        buildConfigField("String", "COMMIT", quoted(env("LAUNCHPAD_ANDROID_COMMIT")))
        buildConfigField("String", "GITHUB_REPO", quoted(env("LAUNCHPAD_GITHUB_REPO", "Wauplin/launchpad")))
        // Firebase Cloud Messaging (the owner's project). All empty: the app never starts Firebase and gets no push.
        buildConfigField("String", "FIREBASE_PROJECT_ID", quoted(env("LAUNCHPAD_FIREBASE_PROJECT_ID")))
        buildConfigField("String", "FIREBASE_APP_ID", quoted(env("LAUNCHPAD_FIREBASE_APP_ID")))
        buildConfigField("String", "FIREBASE_API_KEY", quoted(env("LAUNCHPAD_FIREBASE_API_KEY")))
        buildConfigField("String", "FIREBASE_SENDER_ID", quoted(env("LAUNCHPAD_FIREBASE_SENDER_ID")))
    }

    signingConfigs {
        if (releaseKey) {
            create("release") {
                storeFile = file(keystoreFile)
                storePassword = env("ANDROID_KEYSTORE_PASSWORD")
                keyAlias = env("ANDROID_KEY_ALIAS")
                keyPassword = env("ANDROID_KEY_PASSWORD", env("ANDROID_KEYSTORE_PASSWORD"))
            }
        }
    }

    buildTypes {
        release {
            isMinifyEnabled = true
            isShrinkResources = true
            proguardFiles(getDefaultProguardFile("proguard-android-optimize.txt"), "proguard-rules.pro")
            signingConfig = signingConfigs.getByName(if (releaseKey) "release" else "debug")
        }
    }

    buildFeatures {
        compose = true
        buildConfig = true
    }

    compileOptions {
        sourceCompatibility = JavaVersion.VERSION_17
        targetCompatibility = JavaVersion.VERSION_17
    }

    packaging {
        resources.excludes += setOf("META-INF/{AL2.0,LGPL2.1}", "META-INF/LICENSE*", "META-INF/NOTICE*")
    }
}

kotlin {
    jvmToolchain {
        // Any installed JDK 17 or newer builds it; bytecode targets 17.
    }
    compilerOptions {
        jvmTarget.set(org.jetbrains.kotlin.gradle.dsl.JvmTarget.JVM_17)
    }
}

dependencies {
    implementation(platform(libs.compose.bom))
    implementation(libs.compose.ui)
    implementation(libs.compose.foundation)
    implementation(libs.compose.material3)
    implementation(libs.compose.ui.tooling.preview)
    implementation(libs.activity.compose)
    implementation(libs.lifecycle.runtime.compose)
    implementation(libs.lifecycle.viewmodel.compose)
    implementation(libs.lifecycle.process)
    implementation(libs.browser)
    implementation(libs.datastore.preferences)
    implementation(libs.work.runtime)
    implementation(libs.core.ktx)
    implementation(libs.fragment)
    implementation(libs.firebase.messaging)
    implementation(libs.okhttp)
    implementation(libs.serialization.json)
    implementation(libs.coroutines.android)
    implementation(libs.commonmark)
    implementation(libs.commonmark.gfm.tables)
    implementation(libs.commonmark.gfm.strikethrough)
    implementation(libs.commonmark.autolink)
    implementation(libs.snakeyaml.engine)
    testImplementation(libs.junit)
}

// Web bundles the app draws in sandboxed WebViews: Mermaid for folio diagrams, xterm.js for terminals. Each comes
// from the npm registry at the exact version and integrity of web/pnpm-lock.yaml (the web app's own), so Android and
// the website draw with the same code; nothing is committed and the APK serves them from its assets (no network).
abstract class WebAssets : DefaultTask() {
    @get:InputFile abstract val lock: RegularFileProperty
    @get:OutputDirectory abstract val outputDir: DirectoryProperty

    @TaskAction
    fun fetch() {
        val lockText = lock.get().asFile.readText()
        // Behind an authenticating proxy (Gradle's own `systemProp.https.proxyUser`), answer its challenge.
        System.getProperty("https.proxyUser")?.let { user ->
            Authenticator.setDefault(object : Authenticator() {
                override fun getPasswordAuthentication() = PasswordAuthentication(user, System.getProperty("https.proxyPassword", "").toCharArray())
            })
        }
        val out = outputDir.get().asFile.resolve("web").apply { deleteRecursively(); mkdirs() }
        // package to the files it needs (path in the package to the asset name)
        val wanted = mapOf(
            "mermaid" to mapOf("dist/mermaid.min.js" to "mermaid.min.js"),
            "@xterm/xterm" to mapOf("lib/xterm.js" to "xterm.js", "css/xterm.css" to "xterm.css"),
            "@xterm/addon-fit" to mapOf("lib/addon-fit.js" to "addon-fit.js"),
        )
        for ((name, files) in wanted) {
            val quoted = if (name.startsWith("@")) "'$name@" else "$name@"
            val m = Regex("""(?m)^  ${Regex.escape(quoted)}([0-9][^:']*)'?:\n    resolution: \{integrity: (sha512-[A-Za-z0-9+/=]+)""").find(lockText)
                ?: throw GradleException("$name is not in web/pnpm-lock.yaml")
            val (version, integrity) = m.destructured
            val url = "https://registry.npmjs.org/$name/-/${name.substringAfter('/')}-$version.tgz"
            val bytes = URI(url).toURL().openStream().use { it.readBytes() }
            val sha = "sha512-" + Base64.getEncoder().encodeToString(MessageDigest.getInstance("SHA-512").digest(bytes))
            if (sha != integrity) throw GradleException("$url does not match its integrity in web/pnpm-lock.yaml")
            // A tar reader for the few files needed: 512-byte headers, names under package/.
            val tar = GZIPInputStream(bytes.inputStream()).readBytes()
            var at = 0
            val found = mutableSetOf<String>()
            while (at + 512 <= tar.size) {
                val header = tar.copyOfRange(at, at + 512)
                if (header.all { it == 0.toByte() }) break
                fun field(from: Int, len: Int) = String(header, from, len, Charsets.US_ASCII).trimEnd('\u0000', ' ')
                val prefix = field(345, 155)
                val path = (if (prefix.isEmpty()) "" else "$prefix/") + field(0, 100)
                val size = field(124, 12).trim().ifEmpty { "0" }.toLong(8).toInt()
                val inPackage = path.substringAfter('/')
                files[inPackage]?.let { asset -> out.resolve(asset).writeBytes(tar.copyOfRange(at + 512, at + 512 + size)); found += inPackage }
                at += 512 + ((size + 511) / 512) * 512
            }
            val missing = files.keys - found
            if (missing.isNotEmpty()) throw GradleException("$name $version has no $missing")
        }
    }
}

val webAssets = tasks.register<WebAssets>("webAssets") {
    lock.set(rootProject.file("../web/pnpm-lock.yaml"))
    outputDir.set(layout.buildDirectory.dir("generated/webAssets"))
}

androidComponents {
    onVariants { variant -> variant.sources.assets?.addGeneratedSourceDirectory(webAssets, WebAssets::outputDir) }
}
