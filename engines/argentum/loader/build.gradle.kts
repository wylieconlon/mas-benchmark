// The benchmark's loader and recorder as one more module of argentum's own build. engine.sh copies it to bench/.
plugins {
    id("buildsrc.convention.kotlin-jvm")
    alias(libs.plugins.kotlinPluginSerialization)
}

// Load.kt uses three helpers that argentum's player keeps to its own module.
val player: Configuration = configurations.create("player") { isTransitive = false }

dependencies {
    implementation(project(":ai"))
    implementation(project(":rules-engine"))
    implementation(project(":mtg-sdk"))
    implementation(project(":mtg-sets"))
    implementation(libs.bundles.kotlinxEcosystem)
    runtimeOnly(libs.slf4jApi)
    player(project(":ai"))
}

kotlin {
    compilerOptions.freeCompilerArgs.addAll(player.elements.map { jars -> listOf("-Xfriend-paths=" + jars.joinToString(",") { it.asFile.path }) })
}

// bench/build/classpath.txt: what java needs to run it without Gradle
tasks.register("classpath") {
    val all = sourceSets["main"].runtimeClasspath
    val out = layout.buildDirectory.file("classpath.txt")
    inputs.files(all)
    outputs.file(out)
    doLast { out.get().asFile.writeText(all.asPath) }
}
