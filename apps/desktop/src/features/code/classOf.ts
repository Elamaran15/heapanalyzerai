/** `svc/src/main/java/com/x/Cache.java` -> `com.x.Cache`: the class a source file declares, by Maven/Gradle layout. */
export const classOf = (path: string) => path.replace(/^.*?src\/(main|test)\/java\//, "").replace(/\.java$/, "").replaceAll("/", ".");
