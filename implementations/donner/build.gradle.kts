plugins { java }
repositories { mavenCentral() }
java { toolchain { languageVersion.set(JavaLanguageVersion.of(25)) } }
dependencies { implementation("com.ibm.icu:icu4j:75.1") }
sourceSets.main {
    java.srcDir("src/host/java")
    resources.srcDir("../../stdlib")
    resources.include("standard.santa")
}
tasks.jar {
    manifest { attributes["Main-Class"] = "donner.Main" }
    from(configurations.runtimeClasspath.get().map { zipTree(it) }) {
        include("com/**", "LICENSE", "META-INF/LICENSE*", "META-INF/services/**")
    }
}
val verifyDonner by tasks.registering(JavaExec::class) {
    dependsOn(tasks.testClasses)
    classpath = sourceSets.test.get().runtimeClasspath
    mainClass.set("donner.Tests")
    enableAssertions = true
}
tasks.check { dependsOn(verifyDonner) }
val compileStandard by tasks.registering(JavaExec::class) {
    dependsOn(tasks.classes)
    classpath = sourceSets.main.get().runtimeClasspath
    mainClass.set("donner.LibraryCompiler")
    val source = file("../../stdlib/standard.santa")
    val dest = layout.buildDirectory.file("generated/standard.donner").get().asFile
    inputs.file(source)
    outputs.file(dest)
    doFirst { dest.parentFile.mkdirs() }
    args(source.absolutePath, dest.absolutePath)
}
tasks.jar { from(compileStandard) }
